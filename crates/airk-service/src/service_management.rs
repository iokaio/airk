// SPDX-License-Identifier: Apache-2.0
//! Bounded metadata actor keeps registry I/O off independent native health handlers.
mod actor;
#[cfg(test)]
mod look_tests;
mod mailbox;
#[cfg(test)]
mod mailbox_tests;
mod maintenance;
mod observation;
mod oversized;

use airk_catalog_control::registry_console::{console_page, console_page_role};
use airk_core::{
    catalog_management::CatalogRevisionChanged,
    identity::Incarnation,
    service::{CatalogClock, ControlMethod, ControlResponse, JobError, ProjectBinding},
};
use airk_store::service::registry::{
    ServiceRegistry,
    catalog::look::{self, Eyes, Look},
};
use airk_supervisor::activity::Activity;
use anyhow::{Context, Result};
use std::{
    path::PathBuf,
    sync::mpsc::sync_channel,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

/// The registry has no live registration for the requested binding.
#[derive(Debug)]
pub(crate) struct UnregisteredAdministrativeBinding;

impl std::fmt::Display for UnregisteredAdministrativeBinding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("native administrative binding is not registered")
    }
}

impl std::error::Error for UnregisteredAdministrativeBinding {}

/// The time of one connection, with the look before it.
const CONNECTION_BUDGET: Duration = Duration::from_secs(15);

/// How long a folder change waits for a running automatic check to yield
/// at a safe point before refusing with a timeout message.
const AUTOMATIC_CHECK_STOP_WAIT: Duration = Duration::from_secs(5);
const AUTOMATIC_CHECK_STOP_POLL: Duration = Duration::from_millis(25);

#[cfg(test)]
static BEFORE_STOP_WAIT_POLL_HOOK: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>> =
    std::sync::Mutex::new(None);

#[cfg(test)]
type StopWaitPollResultHook = Box<
    dyn Fn(&anyhow::Result<airk_store::service::registry::YieldAuditObservation>) + Send + Sync,
>;

#[cfg(test)]
static STOP_WAIT_POLL_RESULT_HOOK: std::sync::Mutex<Option<StopWaitPollResultHook>> =
    std::sync::Mutex::new(None);

#[cfg(test)]
fn notify_before_stop_wait_poll() {
    if let Some(hook) = BEFORE_STOP_WAIT_POLL_HOOK
        .lock()
        .expect("stop-wait hook lock")
        .take()
    {
        hook();
    }
}

#[cfg(test)]
fn notify_stop_wait_poll_result(
    result: &anyhow::Result<airk_store::service::registry::YieldAuditObservation>,
) {
    if let Some(hook) = STOP_WAIT_POLL_RESULT_HOOK
        .lock()
        .expect("stop-wait result hook lock")
        .as_ref()
    {
        hook(result);
    }
}

fn unix_ms_now() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

enum PreemptStep {
    SavedReplay,
    Ready {
        project: Option<ProjectBinding>,
    },
    Stopping {
        project: ProjectBinding,
        job: airk_core::identity::Sha256Digest,
    },
}

enum ManagementReply {
    Control(oneshot::Sender<ControlResponse>),
}
impl ManagementReply {
    fn send(self, response: ControlResponse) -> std::result::Result<(), Box<ControlResponse>> {
        match self {
            Self::Control(sender) => sender.send(response).map_err(Box::new),
        }
    }
}
enum Envelope {
    Request(
        Box<ControlMethod>,
        ManagementReply,
        Option<airk_https::admin_plane::NativeDispatchCheck>,
    ),
    Missing(airk_catalog_control::catalog_source_change_control::NativeMissingSourceEvent),
    /// A folder that is over a size limit, with what to leave out.
    Oversized(
        ProjectBinding,
        Box<airk_core::source_policy::OversizedIndex>,
    ),
    AdministrativeRead(
        ProjectBinding,
        airk_supervisor::project_supervisor::ResidentDemand,
        oneshot::Sender<Result<airk_supervisor::project_supervisor::NativeAdministrativeRead>>,
    ),
    /// A review or a change that lets agents read a folder, with the look that
    /// it depends on.
    Looked(
        Box<ControlMethod>,
        Look,
        ManagementReply,
        Option<airk_https::admin_plane::NativeDispatchCheck>,
    ),
    ReconcileCatalog(oneshot::Sender<Result<()>>),
    /// U105: in-process admission of one whole index of an open agent read.
    Open(
        Box<airk_catalog_control::catalog_authority::OpenConnectRequest>,
        Look,
        airk_supervisor::project_supervisor::ResidentDemand,
        oneshot::Sender<Result<airk_supervisor::project_supervisor::ScopedConnectionDelivery>>,
    ),
    PreemptAutomaticAudit {
        index_id: airk_core::index_catalog::IndexId,
        caller: Incarnation,
        key: airk_core::service::RequestKey,
        expected_catalog_revision: Option<airk_core::index_catalog::CatalogRevision>,
        now_ms: u64,
        suspend_ms: u64,
        reply: oneshot::Sender<Result<PreemptStep>>,
    },
    ClearAutomaticAuditSuspension {
        project: ProjectBinding,
        now_ms: u64,
        deadline: Instant,
        reply: oneshot::Sender<Result<()>>,
    },
}

/// Receive under a freeze already observed by the metadata actor. The native
/// admission-release handler can clear recovery admission independently while
/// this receive is pending. This branch retains its known, unexecuted refusal.
fn receive_checkpoint_frozen(
    receiver: &mailbox::Receiver,
    observed: &AtomicBool,
    active: &AtomicUsize,
    accepted_missing: &AtomicUsize,
    after_observation: impl FnOnce(),
) -> bool {
    observed.store(true, Ordering::Release);
    after_observation();
    match receiver.recv_timeout(Duration::from_millis(250)) {
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => false,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => true,
        Ok(envelope) => {
            observed.store(false, Ordering::Release);
            match envelope {
                Envelope::Request(_, reply, _) | Envelope::Looked(_, _, reply, _) => {
                    active.fetch_sub(1, Ordering::AcqRel);
                    let _ = reply.send(ControlResponse::Failure {
                        code: "runtime_upgrade_in_progress".into(),
                    });
                }
                Envelope::AdministrativeRead(_, _, reply) => {
                    active.fetch_sub(1, Ordering::AcqRel);
                    let _ = reply.send(Err(anyhow::anyhow!("runtime_upgrade_in_progress")));
                }
                Envelope::ReconcileCatalog(reply) => {
                    active.fetch_sub(1, Ordering::AcqRel);
                    let _ = reply.send(Err(anyhow::anyhow!("runtime_upgrade_in_progress")));
                }
                Envelope::Open(_, _, _, reply) => {
                    active.fetch_sub(1, Ordering::AcqRel);
                    let _ = reply.send(Err(anyhow::anyhow!("runtime_upgrade_in_progress")));
                }
                Envelope::PreemptAutomaticAudit { reply, .. } => {
                    active.fetch_sub(1, Ordering::AcqRel);
                    let _ = reply.send(Err(anyhow::anyhow!("runtime_upgrade_in_progress")));
                }
                Envelope::ClearAutomaticAuditSuspension { reply, .. } => {
                    active.fetch_sub(1, Ordering::AcqRel);
                    let _ = reply.send(Err(anyhow::anyhow!("runtime_upgrade_in_progress")));
                }
                Envelope::Missing(_) => {
                    active.fetch_sub(1, Ordering::AcqRel);
                    accepted_missing.fetch_sub(1, Ordering::AcqRel);
                }
                // The next failed scan measures the folder again.
                Envelope::Oversized(..) => {
                    active.fetch_sub(1, Ordering::AcqRel);
                }
            }
            true
        }
    }
}

struct MissingReporter {
    sender: Weak<mailbox::Sender>,
    pending: Arc<AtomicUsize>,
    missing: Arc<AtomicUsize>,
}
impl airk_supervisor::source_supervisor::MissingSourceReporter for MissingReporter {
    fn try_report(
        &self,
        event: airk_catalog_control::catalog_source_change_control::NativeMissingSourceEvent,
    ) -> std::result::Result<
        (),
        airk_catalog_control::catalog_source_change_control::NativeMissingSourceEvent,
    > {
        let Some(sender) = self.sender.upgrade() else {
            return Err(event);
        };
        if self
            .missing
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < 32).then_some(n + 1)
            })
            .is_err()
        {
            return Err(event);
        }
        self.pending.fetch_add(1, Ordering::AcqRel);
        match sender.try_send(Envelope::Missing(event)) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.pending.fetch_sub(1, Ordering::AcqRel);
                self.missing.fetch_sub(1, Ordering::AcqRel);
                let envelope = match error {
                    std::sync::mpsc::TrySendError::Full(envelope)
                    | std::sync::mpsc::TrySendError::Disconnected(envelope) => envelope,
                };
                let Envelope::Missing(event) = envelope else {
                    unreachable!("missing-only reporter");
                };
                Err(event)
            }
        }
    }
}
use oversized::OversizedWork;
struct MissingWork {
    event: airk_catalog_control::catalog_source_change_control::NativeMissingSourceEvent,
    nonce: Option<Incarnation>,
    draft: Option<airk_core::catalog_source_draft::SourceMutationDraft>,
    next_attempt: std::time::Instant,
}
impl MissingWork {
    fn advance(
        &mut self,
        registry: &mut ServiceRegistry,
        root: &std::path::Path,
        native: &mut CatalogRuntime,
    ) -> Result<()> {
        if self.draft.is_none() {
            native.reconcile(registry)?;
            if !registry.is_registered(self.event.binding())? {
                return Err(airk_catalog_control::catalog_source_change_control::NativeMissingSourceObsolete::RegistrationRetired.into());
            }
            let current = registry.watch(self.event.binding())?;
            anyhow::ensure!(
                current.project.fencing_generation == self.event.registration_epoch()
                    && current.configuration_epoch == self.event.configuration_epoch()
                    && current.observation.enabled,
                airk_catalog_control::catalog_source_change_control::NativeMissingSourceObsolete::EpochChanged
            );
            let state = registry
                .catalog_state()?
                .ok_or_else(|| anyhow::anyhow!("native missing-source catalog unavailable"))?;
            // Waiting behind an existing fence must not manufacture a second
            // draft that will become stale as that accepted operation commits.
            native.gate.begin_issue(state.namespace, state.revision)?;
            let index = registry
                .catalog_index_for_binding(self.event.binding())?
                .ok_or_else(|| anyhow::anyhow!("native missing-source index unavailable"))?;
            let (namespace, epoch) = registry.saved_request_epoch()?;
            let nonce = match self.nonce {
                Some(nonce) => nonce,
                None => {
                    let nonce = airk_kernel::service_broker::new_instance_id()?;
                    self.nonce = Some(nonce);
                    nonce
                }
            };
            let selection = airk_core::catalog_source_draft::SourceMutationDraftSelection {
                key: airk_core::service::RequestKey {
                    namespace,
                    epoch,
                    nonce,
                },
                expected_catalog_revision: state.revision,
                index_id: index.id,
                change: airk_core::catalog_source_draft::SourceMutationSelection::RetireIndex,
            };
            // Until this succeeds, there is no canonical request and no Store
            // mutation/fence effect. Snapshot refresh retains the event nonce.
            self.draft = Some(
                airk_catalog_control::catalog_source_change_control::draft_missing_from_event(
                    registry,
                    root,
                    &selection,
                    &self.event,
                )?,
            );
        }
        let draft = self
            .draft
            .as_ref()
            .expect("retained canonical native draft");
        if matches!(
            registry.catalog_fence_observation(draft.request.caller, &draft.request.key)?,
            Some(airk_core::catalog_fences::FenceObservation::Pending(_))
        ) {
            anyhow::bail!("native accepted fence continuation pending");
        }
        if let Err(error) =
            (native.coordinator).apply_own_fenced(registry, &draft.request, draft.preview_digest)
        {
            // Nothing was saved, so the next attempt reviews the index as it is then.
            if registry
                .catalog_fence_observation(draft.request.caller, &draft.request.key)?
                .is_none()
            {
                self.draft = None;
                self.nonce = None;
            }
            return Err(error);
        }
        // The watcher commits directly on the metadata actor, without a
        // CatalogApply request returning through the service listener.
        if let Some(on_retired) = &native.on_missing_retired
            && let airk_core::catalog_management::CatalogOperation::RetireIndex { id, .. } =
                draft.request.operation
        {
            on_retired(id);
        }
        native.reconcile(registry)?;
        Ok(())
    }
}

type MissingRetired = Arc<dyn Fn(airk_core::index_catalog::IndexId) + Send + Sync>;

pub(crate) struct CatalogBinding {
    pub gate: airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    pub control: airk_supervisor::project_supervisor::CatalogControlHandle,
    pub registry: ServiceRegistry,
    /// What a call looks at the registered directories with, before it goes to
    /// the owner of the registry.
    pub eyes: Eyes,
    pub on_missing_retired: Option<MissingRetired>,
}
struct CatalogRuntime {
    gate: airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    control: airk_supervisor::project_supervisor::CatalogControlHandle,
    coordinator: airk_supervisor::project_supervisor::NativeCatalogCoordinator,
    policy_completions_pending: bool,
    on_missing_retired: Option<MissingRetired>,
}

/// A saved terminal receipt describes an immutable completed operation, not
/// current live admission. Keep its complete validated proof when unrelated
/// reconciliation fails; every ordinary read/mutation remains fenced below.
fn finalize_catalog_response(
    response: ControlResponse,
    reconcile: impl FnOnce() -> Result<()>,
) -> ControlResponse {
    if matches!(
        response,
        ControlResponse::Failure { .. }
            | ControlResponse::CatalogOutcomeUnknown { .. }
            | ControlResponse::CatalogIndexNameConflict { .. }
            | ControlResponse::SourceChangeBusy { .. }
    ) {
        return response;
    }
    let saved_terminal = matches!(
        &response,
        ControlResponse::CatalogReceipt {
            receipt: Some(metadata),
            fence: Some(airk_core::catalog_fences::FenceObservation::Applied(saved)),
        } if metadata == &saved.metadata && saved.validate().is_ok()
    );
    if reconcile().is_err() && !saved_terminal {
        return ControlResponse::Failure {
            code: "catalog_metadata_saved_outcome_unknown".into(),
        };
    }
    response
}

/// A registry of another AIRK format keeps its typed refusal; every other open
/// failure keeps the generic code.
fn registry_failure_code(error: &anyhow::Error, fallback: &'static str) -> &'static str {
    if error.is::<airk_store::service::registry::catalog::RegistrySchemaUnsupported>() {
        airk_store::service::registry::catalog::RegistrySchemaUnsupported::CODE
    } else {
        fallback
    }
}

#[cfg(test)]
mod receipt_tests;

impl CatalogRuntime {
    fn initialize(
        gate: airk_catalog_control::catalog_admission::NativeCatalogAdmission,
        control: airk_supervisor::project_supervisor::CatalogControlHandle,
        registry: &mut ServiceRegistry,
        source: airk_supervisor::source_supervisor::SourceWake,
        on_missing_retired: Option<MissingRetired>,
    ) -> Result<Self> {
        let control = control.with_source_wake(source);
        let state = registry
            .catalog_state()
            .context("read authenticated startup catalog")?
            .ok_or_else(|| anyhow::anyhow!("native catalog unavailable"))?;
        anyhow::ensure!(
            state.activated
                && state.authority_contract == 1
                && state.policy_contract
                    <= airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT,
            "native catalog authority unavailable"
        );
        // Attach has completed, but no listener has issued a grant. Adopt a
        // committed revision observed since the supervisor was started.
        gate.reconcile_catalog_snapshot(state.namespace, state.revision)
            .context("reconcile startup catalog clock")?;
        gate.begin_issue(state.namespace, state.revision)
            .context("check startup catalog admission")?;
        let mut coordinator = airk_catalog_control::catalog_coordinator::CatalogCoordinator::new(
            gate.clone(),
            control.clone(),
        )?;
        coordinator
            .restore_pending(registry)
            .context("restore durable startup fence")?;
        Ok(Self {
            gate,
            control,
            coordinator,
            // The first maintenance turn establishes whether policy bookkeeping
            // is still pending. It does not gate admission of the listener.
            policy_completions_pending: true,
            on_missing_retired,
        })
    }
    /// Native accepted-result bookkeeping belongs to the existing metadata
    /// owner, never a status read or a replayed frontend mutation. A failed turn
    /// retains ownership until exact saved results can be reconciled.
    fn reconcile_policy_completions(&mut self, registry: &mut ServiceRegistry) -> Result<bool> {
        self.policy_completions_pending = true;
        let completed = registry.catalog_reconcile_policy_completions(16)?;
        self.policy_completions_pending = completed.len() == 16;
        Ok(!completed.is_empty())
    }
    /// U105: admit one whole index of an open agent read, at exactly the
    /// agent selection's revision; a newer clock refuses and is never
    /// rolled forward.
    fn connect_open(
        &self,
        registry: &mut ServiceRegistry,
        request: airk_catalog_control::catalog_authority::OpenConnectRequest,
        look: Look,
        demand: airk_supervisor::project_supervisor::ResidentDemand,
    ) -> Result<airk_supervisor::project_supervisor::ScopedConnectionDelivery> {
        self.reconcile(registry)?;
        anyhow::ensure!(
            self.gate
                .catalog_clock()
                .is_some_and(|clock| clock.namespace == request.namespace
                    && clock.revision == request.selection_ref.catalog_revision),
            airk_catalog_control::catalog_coordinator::CatalogRevisionChanged
        );
        self.control
            .issue_open(request, look, Duration::from_secs(300), demand)
    }
    fn pending_cleanup(&self) -> bool {
        self.policy_completions_pending
            || self.coordinator.has_pending_cleanup()
            || self
                .gate
                .pending_fence_key()
                .map_or(true, |key| key.is_some())
    }

    fn reconcile(&self, registry: &ServiceRegistry) -> Result<()> {
        let (namespace, revision) = catalog_clock(registry)?;
        self.gate.reconcile_catalog_snapshot(namespace, revision)
    }
}
fn trace_scoped_admission_failure(
    kind: &str,
    result: &Result<airk_supervisor::project_supervisor::ScopedConnectionDelivery>,
) {
    if let Err(error) = result
        && airk_host::process_diagnostics::directory().is_some()
    {
        let detail = airk_host::service_logs::FailureDetail::capture(error);
        eprintln!(
            "airk: native {kind} admission failed: {}",
            detail.chain.trim_end()
        );
    }
}

fn catalog_clock(
    registry: &ServiceRegistry,
) -> Result<(Incarnation, airk_core::index_catalog::CatalogRevision)> {
    let state = registry
        .catalog_state()?
        .ok_or_else(|| anyhow::anyhow!("native catalog unavailable"))?;
    anyhow::ensure!(
        state.activated
            && state.authority_contract == 1
            && state.policy_contract
                <= airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT,
        "native catalog authority changed"
    );
    Ok((state.namespace, state.revision))
}

pub struct Management {
    root: PathBuf,
    /// `None` without a catalog.
    eyes: Option<Eyes>,
    supervisor_control: Option<airk_supervisor::project_supervisor::CatalogControlHandle>,
    stop_wait_budget: Duration,
    checkpoint_pause: Arc<AtomicBool>,
    checkpoint_observed: Arc<AtomicBool>,
    sender: Option<Arc<mailbox::Sender>>,
    thread: Option<std::thread::JoinHandle<()>>,
    pending: Arc<AtomicUsize>,
    plans: Arc<AtomicBool>,
    unread: Arc<AtomicBool>,
    missing: Arc<AtomicUsize>,
}

impl Drop for Management {
    fn drop(&mut self) {
        // Do not surrender the service ownership lock while metadata work survives.
        self.sender.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn effect_refusal(
    check: Option<&airk_https::admin_plane::NativeDispatchCheck>,
) -> Option<ControlResponse> {
    check
        .and_then(|check| check().err())
        .map(|code| ControlResponse::Failure { code: code.into() })
}

#[cfg(test)]
fn execute_request(registry: &mut ServiceRegistry, method: ControlMethod) -> ControlResponse {
    let read_only = method.is_registry_observation();
    execute(registry, method).unwrap_or_else(|error| failure_response(&error, read_only))
}
const INVALID_REGISTRY_REQUEST: &str = "invalid_registry_request";
const REGISTRY_OUTCOME_UNKNOWN: &str = "registry_response_unknown_retry_with_key";

/// A write already committed before this read. Even lock contention cannot
/// make the original mutation safe for automatic replay.
fn reply_after_registry_write(result: Result<ControlResponse>) -> Result<ControlResponse> {
    match result {
        Err(error) if airk_store::service::registry::is_sqlite_contention(&error) => {
            Ok(ControlResponse::Failure {
                code: REGISTRY_OUTCOME_UNKNOWN.into(),
            })
        }
        other => other,
    }
}

fn failure_response(error: &anyhow::Error, read_only: bool) -> ControlResponse {
    use airk_store::service::registry::{
        RegistryWalRefusal,
        catalog::{IndexNameConflict, IndexPurgeRefused, source_change::SourceFoldersFixed},
    };
    if let Some(refusal) = error.downcast_ref::<RegistryWalRefusal>() {
        return ControlResponse::Failure {
            code: refusal.code().into(),
        };
    }
    if let Some(conflict) = error.downcast_ref::<IndexNameConflict>() {
        return ControlResponse::CatalogIndexNameConflict {
            code: IndexNameConflict::CODE.into(),
            index_id: conflict.index_id,
        };
    }
    if let Some(refused) = error.downcast_ref::<IndexPurgeRefused>() {
        return ControlResponse::Failure {
            code: refused.code().into(),
        };
    }
    if let Some(refused) = error.downcast_ref::<airk_core::generated_files::GeneratedFilesRefused>()
    {
        return ControlResponse::Failure {
            code: refused.code().into(),
        };
    }
    // An index setup review that refused its folders names why (missing,
    // overlapping, occupied, redirected) instead of the generic code.
    if let Some(refused) =
        error.downcast_ref::<airk_catalog_control::catalog_index_setup_control::IndexSetupRefused>()
    {
        return ControlResponse::Failure {
            code: refused.0.into(),
        };
    }
    if let Some(unknown) = error
        .downcast_ref::<airk_catalog_control::catalog_coordinator::CatalogApplyOutcomeUnknown>(
    ) {
        return unknown.response();
    }
    // Every reviewed call names the revision of the whole catalog. An older one
    // has one code, so a page can tell it from a change that needs a review.
    if error.is::<CatalogRevisionChanged>()
        || error.downcast_ref::<airk_core::catalog_fences::FencePrepareRejected>()
            == Some(&airk_core::catalog_fences::FencePrepareRejected::StaleReview)
    {
        return ControlResponse::Failure {
            code: CatalogRevisionChanged::CODE.into(),
        };
    }
    if error
        .is::<airk_store::service::registry::catalog::source_change::SourceChangeReviewRequired>()
    {
        return ControlResponse::Failure {
            code: "source_change_review_required".into(),
        };
    }
    if error.is::<SourceFoldersFixed>() {
        return ControlResponse::Failure {
            code: SourceFoldersFixed::CODE.into(),
        };
    }
    if error.is::<airk_store::service::registry::ExclusionJobNotCancelable>() {
        return ControlResponse::Failure {
            code: airk_store::service::registry::ExclusionJobNotCancelable::CODE.into(),
        };
    }
    // A folder that overlaps the installation, the private state or index
    // storage is refused alike when the change is reviewed and when it commits.
    if error.is::<airk_store::service::registry::SourceBoundary>() {
        return ControlResponse::Failure {
            code: "index_setup_paths_overlap".into(),
        };
    }
    // A saved rule or an agent choice that does not hold now is refused as a
    // whole, in the review and in the commit.
    if let Some(code) = airk_core::group_rules::refusal_code(error).or_else(|| {
        error
            .is::<airk_core::agent_availability::AvailabilityRefused>()
            .then_some(airk_core::agent_availability::AvailabilityRefused::CODE)
    }) {
        return ControlResponse::Failure { code: code.into() };
    }
    if error.is::<airk_catalog_control::reviewed_folders::ExcludedFolderChanged>() {
        return ControlResponse::Failure {
            code: airk_catalog_control::reviewed_folders::ExcludedFolderChanged::CODE.into(),
        };
    }
    if error.is::<airk_catalog_control::reviewed_folders::ReviewExpired>() {
        return ControlResponse::Failure {
            code: airk_catalog_control::reviewed_folders::ReviewExpired::CODE.into(),
        };
    }
    if let Some(busy) = error.downcast_ref::<airk_core::catalog_source_change::SourceChangeBusy>() {
        return ControlResponse::SourceChangeBusy {
            code: "source_change_jobs_pending".into(),
            busy: busy.clone(),
        };
    }
    // The registry was busy before anything was saved. This is the refusal of a
    // write blocked before mailbox admission, so the same request may come again.
    if error.is::<airk_catalog_control::catalog_coordinator::CatalogApplyRejectedNoEffects>()
        && error.downcast_ref::<airk_core::catalog_fences::FencePrepareRejected>()
            == Some(&airk_core::catalog_fences::FencePrepareRejected::NotStarted)
        && airk_store::service::registry::is_sqlite_contention(error)
    {
        return ControlResponse::Failure {
            code: "registry_busy".into(),
        };
    }
    if error
        .downcast_ref::<airk_catalog_control::catalog_coordinator::CatalogApplyRejectedNoEffects>()
        .is_some()
        || error
            .downcast_ref::<airk_core::catalog_fences::FencePrepareRejected>()
            .is_some()
    {
        return ControlResponse::Failure {
            code: if error
                .is::<airk_catalog_control::catalog_admission::NativeCatalogRetentionFull>()
            {
                "catalog_native_reconciliation_capacity"
            } else {
                "catalog_preparation_rejected"
            }
            .into(),
        };
    }
    // Source reviews can meet a short collection writer handoff before preview.
    // Only a known read may acquire this retry contract, never a mutation.
    if read_only
        && (airk_store::service::registry::source_scope_retryable(error)
            || matches!(
                error.downcast_ref::<std::fs::TryLockError>(),
                Some(std::fs::TryLockError::WouldBlock)
            ))
    {
        return ControlResponse::registry_busy();
    }
    let code = error
        .downcast_ref::<JobError>()
        .map(|code| format!("{code:?}"))
        .or_else(|| {
            error
                .downcast_ref::<airk_core::service_events::EventError>()
                .map(ToString::to_string)
        })
        .or_else(|| {
            error
                .downcast_ref::<airk_core::service_maintenance::PlanError>()
                .map(ToString::to_string)
        })
        .or_else(|| {
            (error.is::<airk_store::service::data_scope::ForeignDataRoot>()
                || error.is::<airk_store::service::data_scope::UnboundDataRoot>())
            .then(|| "data_root_scope_conflict".into())
        })
        .unwrap_or_else(|| {
            // Keep the same refusal as a write blocked before mailbox admission.
            // Typed uncertain outcomes and other refusals have already returned.
            if !read_only && airk_store::service::registry::is_sqlite_contention(error) {
                "registry_busy".into()
            } else {
                INVALID_REGISTRY_REQUEST.into()
            }
        });
    ControlResponse::Failure { code }
}

fn retirement_diagnostic_operation(method: &ControlMethod) -> Option<&'static str> {
    match method {
        ControlMethod::CatalogDetail { .. } => Some("catalog_detail"),
        ControlMethod::CatalogPage { .. } => Some("catalog_page"),
        ControlMethod::RequestEpoch => Some("request_epoch"),
        ControlMethod::CatalogSourceMutationDraft { .. } => Some("catalog_source_mutation_draft"),
        _ => None,
    }
}

fn registry_error_response(
    root: &std::path::Path,
    operation: Option<&'static str>,
    error: &anyhow::Error,
    read_only: bool,
) -> ControlResponse {
    let response = failure_response(error, read_only);
    if let Some(operation) = operation {
        let diagnostic_code = match &response {
            ControlResponse::Failure { code }
                if matches!(
                    code.as_str(),
                    INVALID_REGISTRY_REQUEST | CatalogRevisionChanged::CODE
                ) =>
            {
                Some(code.as_str())
            }
            _ if operation == "catalog_source_mutation_draft" => {
                Some("catalog_source_draft_failed")
            }
            _ => None,
        };
        if let Some(code) = diagnostic_code {
            let _ = airk_host::service_logs::record_service_error(root, operation, code, error);
        }
    }
    response
}

/// A first apply that names an older catalog is refused before any native work,
/// so its outcome is known: nothing changed. A saved receipt or fence, or a
/// close that this service still holds, keeps its own replay and recovery.
fn refuse_stale_apply(
    registry: &ServiceRegistry,
    request: &airk_core::catalog_management::CatalogRequest,
    catalog: Option<&CatalogRuntime>,
) -> Result<()> {
    request.validate()?;
    let Some(state) = registry.catalog_state()? else {
        return Ok(());
    };
    if state.namespace != request.key.namespace
        || state.revision == request.expected_catalog_revision
        || registry
            .catalog_saved_observation(request.caller, &request.key)?
            .is_some()
        || catalog.is_some_and(|native| {
            !native
                .gate
                .pending_fence_key()
                .is_ok_and(|pending| pending.is_none())
        })
    {
        return Ok(());
    }
    Err(anyhow::Error::new(CatalogRevisionChanged)
        .context(airk_catalog_control::catalog_coordinator::CatalogApplyRejectedNoEffects))
}

/// A new folder with exclusions is refused if they do not name the folders of
/// its review.
fn confirm_setup(
    registry: &mut ServiceRegistry,
    method: &ControlMethod,
    catalog: Option<&CatalogRuntime>,
) -> Result<()> {
    let ControlMethod::CatalogIndexSetupApply { draft } = method else {
        return Ok(());
    };
    draft.validate()?;
    airk_catalog_control::reviewed_folders::confirm_setup(
        registry,
        catalog.map(|native| native.gate.reviewed_folders()),
        &draft.request,
    )
}

/// Keep which folders the exclusions of a new folder name in its review, and name
/// those that AIRK cannot follow.
fn reviewed_setup(
    gate: Option<&airk_catalog_control::catalog_admission::NativeCatalogAdmission>,
    mut response: ControlResponse,
) -> ControlResponse {
    if let ControlResponse::CatalogIndexSetupDraft {
        draft,
        untracked_folders,
        ..
    } = &mut response
        && let Some(gate) = gate
    {
        match gate.reviewed_folders().review_setup(&draft.request) {
            Ok(untracked) => *untracked_folders = untracked,
            Err(error) => return failure_response(&error, true),
        }
    }
    response
}

/// The native registry operation shared by all management request transports.
fn registry_request(
    registry: &mut ServiceRegistry,
    root: &std::path::Path,
    method: ControlMethod,
    catalog: Option<&mut CatalogRuntime>,
) -> ControlResponse {
    let routed = confirm_setup(registry, &method, catalog.as_deref())
        .and_then(|()| {
            airk_catalog_control::catalog_index_setup_control::execute(registry, root, &method)
        })
        .and_then(|setup| match setup {
            Some(response) => Ok(Some(response)),
            None => catalog_request(registry, root, &method, catalog),
        });
    let read_only = method.is_registry_observation();
    let operation = retirement_diagnostic_operation(&method);
    let result = match routed {
        Ok(Some(response)) => Ok(response),
        Ok(None) => execute(registry, method),
        Err(error) => Err(match &method {
            ControlMethod::CatalogApply { request, .. } => {
                airk_catalog_control::catalog_coordinator::CatalogApplyOutcomeUnknown::capture(
                    registry, request, error,
                )
            }
            _ => error,
        }),
    };
    result.unwrap_or_else(|error| registry_error_response(root, operation, &error, read_only))
}

/// Keep which folder an exclusion names in this review. Its apply needs it.
fn reviewed_folders(
    catalog: Option<&CatalogRuntime>,
    request: &airk_core::catalog_management::CatalogRequest,
) -> Result<airk_catalog_control::reviewed_folders::FolderReview> {
    catalog.map_or_else(
        || Ok(Default::default()),
        |native| native.gate.reviewed_folders().review(request),
    )
}

fn catalog_request(
    registry: &mut ServiceRegistry,
    control: &std::path::Path,
    method: &ControlMethod,
    catalog: Option<&mut CatalogRuntime>,
) -> Result<Option<ControlResponse>> {
    match method {
        ControlMethod::CatalogPolicyStatus { index_id } => {
            let snapshot = registry.catalog_policy_status(*index_id)?;
            let job = snapshot
                .as_ref()
                .map(|snapshot| registry.job(snapshot.job))
                .transpose()?;
            Ok(Some(ControlResponse::CatalogPolicyStatus {
                index_id: *index_id,
                snapshot,
                job,
            }))
        }
        ControlMethod::CatalogIndexRetirementEvidence { index_id } => {
            Ok(Some(ControlResponse::CatalogIndexRetirementEvidence {
                index_id: *index_id,
                evidence: registry.catalog_index_retirement_evidence(*index_id)?,
            }))
        }
        ControlMethod::CatalogSourceChangeObservation { begin_operation } => {
            Ok(Some(ControlResponse::CatalogSourceChangeObservation {
                observation: registry.catalog_source_change_observation(*begin_operation)?,
            }))
        }
        ControlMethod::CatalogSourceMutationDraft { selection } => {
            let draft = airk_catalog_control::catalog_source_change_control::draft(
                registry, control, selection,
            )?;
            if matches!(
                selection.change,
                airk_core::catalog_source_draft::SourceMutationSelection::TrimPath { .. }
                    | airk_core::catalog_source_draft::SourceMutationSelection::UnblockPath { .. }
                    | airk_core::catalog_source_draft::SourceMutationSelection::ReplaceSizeExclusions { .. }
                    | airk_core::catalog_source_draft::SourceMutationSelection::ChooseGeneratedFiles { .. }
                    | airk_core::catalog_source_draft::SourceMutationSelection::AddRoot { .. }
                    | airk_core::catalog_source_draft::SourceMutationSelection::RemoveRoot { .. }
            ) && let Ok(now_ms) = unix_ms_now()
            {
                let _ = registry.suspend_automatic_audit_for_index(
                    selection.index_id,
                    now_ms,
                    airk_store::service::registry::REVIEW_AUDIT_SUSPEND_MS,
                );
            }
            let folders = reviewed_folders(catalog.as_deref(), &draft.request)?;
            Ok(Some(ControlResponse::CatalogSourceMutationDraft {
                draft,
                folder_tracking: folders.tracking,
                untracked_folders: folders.untracked,
            }))
        }
        // This decides only whether the index may be measured. The service
        // measures it afterwards, without the registry.
        ControlMethod::CatalogPolicyMeasure {
            request,
            preview_digest,
        } => {
            anyhow::ensure!(
                matches!(
                    request.operation,
                    airk_core::catalog_management::CatalogOperation::ChangeIndexPolicy { .. }
                ),
                "only a change of exclusions is measured"
            );
            airk_catalog_control::catalog_source_change_control::review_request(
                registry,
                control,
                request,
                Some(*preview_digest),
            )?;
            Ok(Some(ControlResponse::CatalogPolicyMeasured {
                request_digest: request.identity()?,
                size_check: airk_core::size_exclusions::SizeCheck::Unavailable {},
                generated_files: None,
            }))
        }
        ControlMethod::CatalogPreview { request }
            if matches!(
                request.operation,
                airk_core::catalog_management::CatalogOperation::BeginIndexSourceChange { .. }
                    | airk_core::catalog_management::CatalogOperation::ChangeIndexPolicy { .. }
                    | airk_core::catalog_management::CatalogOperation::CompleteIndexSourceChange { .. }
                    | airk_core::catalog_management::CatalogOperation::RetireIndex { .. }
            ) =>
        {
            let draft = airk_catalog_control::catalog_source_change_control::review_request(
                registry, control, request, None,
            )?;
            reviewed_folders(catalog.as_deref(), &draft.request)?;
            if let airk_core::catalog_management::CatalogOperation::ChangeIndexPolicy { id, .. }
            | airk_core::catalog_management::CatalogOperation::BeginIndexSourceChange {
                id,
                ..
            } = &request.operation
                && let Ok(now_ms) = unix_ms_now()
            {
                let _ = registry.suspend_automatic_audit_for_index(
                    *id,
                    now_ms,
                    airk_store::service::registry::REVIEW_AUDIT_SUSPEND_MS,
                );
            }
            Ok(Some(ControlResponse::CatalogPreview {
                preview: draft.preview,
                preview_digest: draft.preview_digest,
            }))
        }
        ControlMethod::CatalogApply {
            request,
            preview_digest,
        } => {
            refuse_stale_apply(registry, request, catalog.as_deref())?;
            if matches!(
                request.operation,
                airk_core::catalog_management::CatalogOperation::BeginIndexSourceChange { .. }
                    | airk_core::catalog_management::CatalogOperation::ChangeIndexPolicy { .. }
                    | airk_core::catalog_management::CatalogOperation::CompleteIndexSourceChange { .. }
                    | airk_core::catalog_management::CatalogOperation::RetireIndex { .. }
            ) && matches!(
                registry.catalog_fence_observation(request.caller, &request.key),
                Ok(None)
            ) && registry
                .catalog_receipt(request.caller, &request.key)?
                .is_none()
            {
                // Only first public admission is rebuilt from native state.
                // Exact saved event/completion replays remain authoritative.
                airk_catalog_control::catalog_source_change_control::review_request(
                    registry,
                    control,
                    request,
                    Some(*preview_digest),
                )
                .map_err(|error| {
                    if error
                        .downcast_ref::<airk_core::catalog_source_change::SourceChangeBusy>()
                        .is_some()
                    {
                        error.context(airk_catalog_control::catalog_coordinator::CatalogApplyRejectedNoEffects)
                    } else {
                        error
                    }
                })?;
            }
            if request.operation.requires_authority_fence() {
                let Some(native) = catalog else {
                    return Ok(Some(ControlResponse::Failure {
                        code: "catalog_authority_fence_unavailable".into(),
                    }));
                };
                let receipt =
                    native
                        .coordinator
                        .apply_fenced(registry, request, *preview_digest)?;
                return Ok(Some(ControlResponse::CatalogApplied {
                    receipt: receipt.metadata.clone(),
                    fenced_receipt: Some(receipt),
                }));
            }
            if let Some(native) = catalog {
                // Complete saved replays precede stale input checks. New writes
                // may not advance around an unresolved native authority fence.
                if let Some(receipt) = registry.catalog_receipt(request.caller, &request.key)? {
                    anyhow::ensure!(
                        receipt.request_digest == request.identity()?
                            && !receipt.authority_fence_required,
                        "catalog request key conflict"
                    );
                    return Ok(Some(ControlResponse::CatalogApplied {
                        receipt,
                        fenced_receipt: None,
                    }));
                }
                native.reconcile(registry)?;
                let state = registry
                    .catalog_state()?
                    .ok_or_else(|| anyhow::anyhow!("catalog unavailable"))?;
                native.gate.begin_issue(state.namespace, state.revision)?;
            }
            Ok(Some(ControlResponse::CatalogApplied {
                receipt: registry.catalog_apply(request, *preview_digest)?,
                fenced_receipt: None,
            }))
        }
        ControlMethod::CatalogReceipt { caller, key } => Ok(Some(
            airk_supervisor::project_supervisor::NativeCatalogCoordinator::observe_receipt(
                registry,
                catalog.map(|native| &mut native.coordinator),
                *caller,
                key,
            )?,
        )),
        _ => Ok(None),
    }
}

fn execute(registry: &mut ServiceRegistry, method: ControlMethod) -> Result<ControlResponse> {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .try_into()?;
    Ok(match method {
        ControlMethod::AdminNativeOpen { .. }
        | ControlMethod::AdminNativeCall { .. }
        | ControlMethod::AdminNativeRead { .. }
        | ControlMethod::AdminNativeCancel { .. }
        | ControlMethod::AdminNativeClose { .. } => ControlResponse::Failure {
            code: "native_admin_owner_required".into(),
        },
        ControlMethod::CatalogPage { request } => ControlResponse::CatalogPage {
            page: if request.kind == airk_core::catalog_management::CatalogKind::Memberships
                && request.project_id.is_some()
            {
                registry.catalog_live_group_page(&request)
            } else {
                registry.catalog_page(&request)
            }
            .context("read requested catalog page")?,
            capabilities: airk_store::service::registry::catalog::capabilities(),
        },
        ControlMethod::CatalogDetail {
            entity,
            expected_catalog_revision,
        } => ControlResponse::CatalogDetail {
            detail: registry
                .catalog_detail(&entity, expected_catalog_revision)
                .context("read requested catalog entity")?,
            capabilities: airk_store::service::registry::catalog::capabilities(),
        },
        ControlMethod::CatalogContext {
            host,
            key,
            expected_catalog_revision,
        } => ControlResponse::CatalogDetail {
            detail: registry.catalog_detail(
                &airk_core::catalog_management::CatalogEntity::ContextKey { host, key },
                expected_catalog_revision,
            )?,
            capabilities: airk_store::service::registry::catalog::capabilities(),
        },
        ControlMethod::CatalogLegacyBinding {
            project,
            expected_catalog_revision,
        } => ControlResponse::CatalogLegacyBinding {
            observation: airk_catalog_control::catalog_host_context::legacy_binding(
                registry,
                project,
                expected_catalog_revision,
            )?,
        },
        ControlMethod::CatalogHostContext {
            key,
            expected_catalog_revision,
        } => ControlResponse::CatalogHostContext {
            descriptor: airk_catalog_control::catalog_host_context::NativeHostContext::load(
                registry,
                key,
                expected_catalog_revision,
            )?
            .descriptor()
            .clone(),
            capabilities: airk_store::service::registry::catalog::capabilities(),
        },
        ControlMethod::CatalogPreview { request } => {
            let preview = registry.catalog_preview(&request)?;
            let preview_digest = preview.identity()?;
            ControlResponse::CatalogPreview {
                preview,
                preview_digest,
            }
        }
        ControlMethod::CatalogReceipt { caller, key } => ControlResponse::CatalogReceipt {
            receipt: registry.catalog_receipt(caller, &key)?,
            fence: None,
        },
        ControlMethod::CatalogApply {
            request,
            preview_digest,
        } => {
            // A durable replay is checked before stale revision/epoch guards.
            // Until native admission AND delivery fences are wired, metadata
            // commits requiring those fences must never be reported as complete.
            let saved = registry.catalog_receipt(request.caller, &request.key)?;
            let requires_fence = match saved {
                Some(ref receipt) => receipt.authority_fence_required,
                None => registry.catalog_preview(&request)?.authority_fence_required,
            };
            if requires_fence {
                ControlResponse::Failure {
                    code: "catalog_authority_fence_unavailable".into(),
                }
            } else {
                ControlResponse::CatalogApplied {
                    receipt: registry.catalog_apply(&request, preview_digest)?,
                    fenced_receipt: None,
                }
            }
        }
        ControlMethod::PlanCreate {
            caller,
            key,
            request,
        } => ControlResponse::Plan {
            plan: registry.create_maintenance_plan(
                caller,
                &key,
                &request,
                now_ms,
                airk_host::runtime_pair::engine_identity()?,
            )?,
        },
        ControlMethod::Plan { id } => ControlResponse::Plan {
            plan: registry.maintenance_plan(id)?,
        },
        ControlMethod::PlanItems { id, after, limit } => ControlResponse::PlanItems {
            page: registry.maintenance_plan_page(id, after, limit)?,
        },
        ControlMethod::PlanExecute {
            id,
            preview,
            allow_fallback,
        } => ControlResponse::Plan {
            plan: registry.approve_maintenance_plan(id, preview, allow_fallback, now_ms)?,
        },
        ControlMethod::PlanCancel { id } => ControlResponse::Plan {
            plan: registry.cancel_maintenance_plan(id, now_ms)?,
        },
        ControlMethod::Register { project } => {
            airk_kernel::service_projects::validate(&project)?;
            registry.register(&project)?;
            return reply_after_registry_write(
                registry
                    .get(project.binding)
                    .map(|project| ControlResponse::Registered { project }),
            );
        }
        ControlMethod::Console {
            after,
            revision,
            limit,
        } => ControlResponse::Console {
            page: console_page(registry, after, revision, limit, now_ms)?,
        },
        ControlMethod::Projects {
            after,
            revision,
            limit,
        } => ControlResponse::Projects {
            page: registry.list(after, revision, limit)?,
        },
        ControlMethod::InactiveConsole {
            after,
            revision,
            limit,
        } => ControlResponse::Console {
            page: console_page_role(registry, after, revision, limit, now_ms, true)?,
        },
        ControlMethod::Maintenance { project } => {
            registry.get(project)?;
            ControlResponse::Maintenance {
                project,
                observation: registry.maintenance_observation(project)?,
                retrying: registry.maintenance_retrying(project)?,
            }
        }
        ControlMethod::Watch { project } => ControlResponse::Watch {
            project,
            observation: registry.watch(project)?.observation,
        },
        ControlMethod::Progress { project, .. } => {
            let paused = registry.get(project)?.paused;
            let pending_job = registry.pending_job_observation(project)?;
            let mut queued_jobs = registry.queued_jobs_observation(project, 17)?;
            let queue_truncated = queued_jobs.len() > 16;
            queued_jobs.truncate(16);
            let pending_paused = paused
                && pending_job
                    .as_ref()
                    .map(|job| registry.job_runs_while_paused(job.id))
                    .transpose()?
                    .is_some_and(|runs| !runs);
            ControlResponse::Progress {
                schema: airk_core::service_progress::ProgressSchema::V2,
                project,
                observation: registry.progress_observation(project)?.map(Box::new),
                pending_job,
                queued_jobs,
                queue_truncated: Some(queue_truncated),
                project_paused: Some(paused),
                pending_paused: Some(pending_paused),
                observed_unix_ms: Some(now_ms),
            }
        }
        ControlMethod::Inspection { project } => ControlResponse::Inspection {
            project,
            observation: registry.inspection(project)?.map(Box::new),
            cached: true,
        },
        ControlMethod::ConfigureWatch { project, enabled } => {
            registry.configure_watch(project, enabled)?;
            return reply_after_registry_write(registry.watch(project).map(|saved| {
                ControlResponse::Watch {
                    project,
                    observation: saved.observation,
                }
            }));
        }
        ControlMethod::RequestEpoch => {
            let (namespace, epoch) = registry
                .request_epoch()
                .context("obtain current request epoch")?;
            ControlResponse::RequestEpoch { namespace, epoch }
        }
        ControlMethod::RequestReceipt {
            caller,
            key,
            project,
        } => {
            let (job, expired) = registry.request_receipt(caller, &key)?;
            if let (Some(project), Some(job)) = (project, job.as_ref()) {
                anyhow::ensure!(project == job.project, "crossed_request_project");
            }
            let removed_project = match project {
                Some(project)
                    if registry.project_was_removed(project)?
                        || !registry.is_registered(project)?
                            && registry.retained_project(project).is_ok() =>
                {
                    Some(project)
                }
                _ => None,
            };
            ControlResponse::RequestReceipt {
                job,
                expired,
                removed_project,
            }
        }
        ControlMethod::Events {
            project,
            cursor,
            limit,
        } => ControlResponse::Events {
            page: registry.events(project, cursor.as_ref(), limit)?,
        },
        ControlMethod::ConfigurationResult { id } => ControlResponse::Configuration {
            job: registry.job(id)?,
            result: registry.configuration_result(id)?,
        },
        ControlMethod::ConfigureProject {
            project,
            caller,
            key,
            request,
        } => ControlResponse::Job {
            job: registry.enqueue_configuration(
                project,
                caller,
                &key,
                &request,
                airk_host::runtime_pair::engine_identity()?,
            )?,
        },
        ControlMethod::Enqueue {
            project,
            caller,
            key,
            kind,
        } => ControlResponse::Job {
            job: registry.enqueue(project, caller, &key, kind)?,
        },
        ControlMethod::Job { id } => ControlResponse::Job {
            job: registry.job(id)?,
        },
        ControlMethod::Pause { project, paused } => {
            registry.pause(project, paused)?;
            return reply_after_registry_write(
                registry
                    .get(project)
                    .map(|project| ControlResponse::Registered { project }),
            );
        }
        ControlMethod::Cancel { id } => ControlResponse::Job {
            job: registry.request_user_cancellation(id)?,
        },
        ControlMethod::CancelPending { id } => ControlResponse::Job {
            job: registry.cancel_user_pending(id)?,
        },
        ControlMethod::Logs { .. }
        | ControlMethod::ScopedLogs { .. }
        | ControlMethod::Health
        | ControlMethod::Shutdown
        | ControlMethod::PrepareUpgradeCheckpoint { .. }
        | ControlMethod::ObserveUpgradeCheckpoint { .. }
        | ControlMethod::UpgradeRecoveryProbe { .. }
        | ControlMethod::ReleaseUpgradeAdmission { .. }
        | ControlMethod::HttpEndpoint
        | ControlMethod::Connect { .. }
        | ControlMethod::NativeRead { .. }
        | ControlMethod::CatalogIndexSetupDraft { .. }
        | ControlMethod::CatalogIndexMoveDraft { .. }
        | ControlMethod::CatalogSourceMutationDraft { .. }
        | ControlMethod::CatalogSourceChangeObservation { .. }
        | ControlMethod::CatalogPolicyStatus { .. }
        | ControlMethod::CatalogMissingExclusions { .. }
        | ControlMethod::CatalogIndexRetirementEvidence { .. }
        | ControlMethod::CatalogIndexSetupMeasure { .. }
        | ControlMethod::CatalogPolicyMeasure { .. }
        | ControlMethod::CatalogIndexSetupApply { .. }
        | ControlMethod::CatalogIndexSetupReceipt { .. }
        | ControlMethod::SourceStatus
        | ControlMethod::Resources
        | ControlMethod::Workers { .. }
        | ControlMethod::Worker { .. }
        | ControlMethod::RestartProject { .. }
        | ControlMethod::ConfigureResources { .. }
        | ControlMethod::IndexStatus { .. }
        | ControlMethod::AgentTool { .. }
        | ControlMethod::EvidenceRead { .. }
        | ControlMethod::LocationTree { .. }
        | ControlMethod::AgentSettings { .. }
        | ControlMethod::AgentSettingsApply { .. }
        | ControlMethod::AgentSettingsApplyOwner { .. }
        | ControlMethod::Lifecycle { .. }
        | ControlMethod::LifecycleStatus
        | ControlMethod::RecordClientError { .. }
        | ControlMethod::ResolveProject { .. }
        | ControlMethod::ClientRequestPrepare { .. }
        | ControlMethod::ClientRequestList {}
        | ControlMethod::ClientRequestSubmit { .. }
        | ControlMethod::ClientRequestForget { .. }
        | ControlMethod::PlanRegistration { .. }
        | ControlMethod::PrepareStorage { .. }
        | ControlMethod::PrepareConfiguration { .. }
        | ControlMethod::WindowOpen { .. }
        | ControlMethod::WindowRenew { .. }
        | ControlMethod::WindowClose { .. }
        | ControlMethod::WindowScopeGrant { .. }
        | ControlMethod::WindowScopeRelease { .. }
        | ControlMethod::AbandonLifecycle { .. }
        | ControlMethod::StorageInventory {}
        | ControlMethod::StoragePurgePlan { .. }
        | ControlMethod::StoragePurge { .. }
        | ControlMethod::LoginStartup { .. }
        | ControlMethod::KeepRunning { .. }
        | ControlMethod::StartupSettings { .. }
        | ControlMethod::FolderBrowse { .. }
        | ControlMethod::AgentEndpoint {}
        | ControlMethod::WorkspaceScopeDefault(_)
        | ControlMethod::WorkspaceScopeDefaults {} => {
            anyhow::bail!("not a registry method")
        }
    })
}

fn logs_response(root: &std::path::Path, limit: usize) -> ControlResponse {
    match airk_host::service_logs::recent(root, limit) {
        Ok(page) => ControlResponse::Logs { page },
        Err(_) => ControlResponse::Failure {
            code: "diagnostic_logs_unavailable".into(),
        },
    }
}

fn under_look<T>(
    registry: &mut ServiceRegistry,
    look: Option<&Look>,
    work: impl FnOnce(&mut ServiceRegistry) -> T,
) -> T {
    match look {
        Some(look) => registry.with_look(look, work),
        None => work(registry),
    }
}

impl maintenance::RegistryOwner {
    fn dispatch(&mut self, queued: mailbox::Queued, ctx: &maintenance::Context) {
        let deadline = queued.observation_deadline(Instant::now(), false);
        let envelope = queued.request;
        let registry = &mut self.registry;
        let catalog = &mut self.catalog;
        let missing_work = &mut self.missing_work;
        let oversized_work = &mut self.oversized_work;
        let (method, look, reply, effect_check) = match envelope {
            Envelope::AdministrativeRead(project, demand, sender) => {
                if sender.is_closed() {
                    ctx.active.fetch_sub(1, Ordering::AcqRel);
                    return;
                }
                let result = match (registry.as_ref(), catalog.as_ref()) {
                    (Ok(registry), Some(native)) => native.reconcile(registry).and_then(|_| {
                        anyhow::ensure!(
                            registry.is_registered(project)?,
                            UnregisteredAdministrativeBinding
                        );
                        anyhow::ensure!(!sender.is_closed(), "native administrative caller closed");
                        native.control.administrative_read(project, demand)
                    }),
                    _ => Err(anyhow::anyhow!("native administrative catalog unavailable")),
                };
                ctx.active.fetch_sub(1, Ordering::AcqRel);
                let _ = sender.send(result);
                return;
            }
            Envelope::ReconcileCatalog(sender) => {
                let result = match (registry.as_ref(), catalog.as_ref()) {
                    (Ok(registry), Some(native)) => native.reconcile(registry),
                    _ => Err(anyhow::anyhow!("native catalog authority unavailable")),
                };
                ctx.active.fetch_sub(1, Ordering::AcqRel);
                let _ = sender.send(result);
                return;
            }
            Envelope::Open(request, look, demand, sender) => {
                let result = match (registry.as_mut(), catalog.as_ref()) {
                    (Ok(registry), Some(native)) => {
                        native.connect_open(registry, *request, look, demand)
                    }
                    _ => Err(anyhow::anyhow!("catalog_authority_unavailable")),
                };
                trace_scoped_admission_failure("open", &result);
                ctx.active.fetch_sub(1, Ordering::AcqRel);
                match result {
                    Ok(delivery) => delivery.handoff_native(sender),
                    Err(error) => {
                        let _ = sender.send(Err(error));
                    }
                }
                return;
            }
            Envelope::PreemptAutomaticAudit {
                index_id,
                caller,
                key,
                expected_catalog_revision,
                now_ms,
                suspend_ms,
                reply,
            } => {
                let result = match registry.as_mut() {
                    Ok(registry) => (|| -> Result<PreemptStep> {
                        if let Some(state) = registry.catalog_state()? {
                            if registry.catalog_saved_observation(caller, &key)?.is_some() {
                                return Ok(PreemptStep::SavedReplay);
                            }
                            if let Some(expected) = expected_catalog_revision
                                && state.revision != expected
                            {
                                return Err(CatalogRevisionChanged.into());
                            }
                        }
                        match registry
                            .preempt_automatic_audit_for_index(index_id, now_ms, suspend_ms)?
                        {
                            airk_store::service::registry::AutomaticAuditPreempt::Ready {
                                project,
                            } => Ok(PreemptStep::Ready { project }),
                            airk_store::service::registry::AutomaticAuditPreempt::Stopping {
                                project,
                                job,
                            } => Ok(PreemptStep::Stopping { project, job }),
                        }
                    })(),
                    Err(error) => Err(anyhow::anyhow!(registry_failure_code(
                        error,
                        "registry_unavailable"
                    ))),
                };
                ctx.active.fetch_sub(1, Ordering::AcqRel);
                let _ = reply.send(result);
                return;
            }
            Envelope::ClearAutomaticAuditSuspension {
                project,
                now_ms,
                deadline,
                reply,
            } => {
                let result = match registry.as_mut() {
                    Ok(registry) => registry.with_busy_deadline(deadline, |registry| {
                        registry.clear_automatic_audit_suspension(project, now_ms)
                    }),
                    Err(error) => Err(anyhow::anyhow!(registry_failure_code(
                        error,
                        "registry_unavailable"
                    ))),
                };
                ctx.active.fetch_sub(1, Ordering::AcqRel);
                let _ = reply.send(result);
                return;
            }
            Envelope::Request(method, reply, check) => (*method, None, reply, check),
            Envelope::Looked(method, look, reply, check) => (*method, Some(look), reply, check),
            Envelope::Oversized(project, measured) => {
                let work = OversizedWork::new(project, measured, Instant::now());
                match oversized_work
                    .iter_mut()
                    .find(|known| known.project == project)
                {
                    // The newest scan is the one that counts.
                    Some(known) => *known = work,
                    None => oversized_work.push_back(work),
                }
                // It can wait for the user's work for a long time. It holds up
                // neither an upgrade nor the end of the service, because the
                // next failed scan measures the folder again.
                ctx.active.fetch_sub(1, Ordering::AcqRel);
                return;
            }
            Envelope::Missing(event) => {
                if missing_work.iter().any(|work| {
                    work.event.binding() == event.binding()
                        && work.event.registration_epoch() == event.registration_epoch()
                        && work.event.configuration_epoch() == event.configuration_epoch()
                }) {
                    ctx.active.fetch_sub(1, Ordering::AcqRel);
                    ctx.missing.fetch_sub(1, Ordering::AcqRel);
                } else {
                    missing_work.push_back(MissingWork {
                        event,
                        nonce: None,
                        draft: None,
                        next_attempt: std::time::Instant::now(),
                    });
                }
                return;
            }
        };
        if let Some(refusal) = effect_refusal(effect_check.as_ref()) {
            ctx.active.fetch_sub(1, Ordering::AcqRel);
            let _ = reply.send(refusal);
            return;
        }
        let observation = method.is_registry_observation();
        let snapshot = method.is_saved_registry_observation();
        if observation && deadline <= Instant::now() {
            ctx.active.fetch_sub(1, Ordering::AcqRel);
            let _ = reply.send(ControlResponse::registry_busy());
            return;
        }
        let source_changed = matches!(
            method,
            ControlMethod::ConfigureWatch { .. }
                | ControlMethod::CatalogIndexSetupApply { .. }
                | ControlMethod::Register { .. }
        );
        let changes_catalog = matches!(
            method,
            ControlMethod::CatalogApply { .. } | ControlMethod::CatalogIndexSetupApply { .. }
        );
        let plan_changed = matches!(
            method,
            ControlMethod::PlanCreate { .. }
                | ControlMethod::PlanExecute { .. }
                | ControlMethod::PlanCancel { .. }
        );
        let response = match method {
            ControlMethod::Logs { limit } => logs_response(&ctx.root, limit),
            method => match registry.as_mut() {
                Ok(registry) => {
                    let log_root = ctx.root.clone();
                    airk_store::diagnostics::with_private_index_maintenance_log(
                        move |error| {
                            let _ = airk_host::service_logs::record_service_error(
                                &log_root,
                                "index_maintenance",
                                airk_store::diagnostics::INDEX_MAINTENANCE_ERROR_CODE,
                                error,
                            );
                        },
                        || {
                            if observation {
                                let reconcile_receipt =
                                    matches!(method, ControlMethod::CatalogReceipt { .. });
                                let operation = retirement_diagnostic_operation(&method);
                                return registry
                                    .with_busy_deadline(deadline, |registry| {
                                        let response =
                                            under_look(registry, look.as_ref(), |registry| {
                                                if snapshot {
                                                    registry.with_read_snapshot(|registry| {
                                                        Ok(reviewed_setup(
                                                            catalog
                                                                .as_ref()
                                                                .map(|native| &native.gate),
                                                            registry_request(
                                                                registry, &ctx.root, method, None,
                                                            ),
                                                        ))
                                                    })
                                                } else {
                                                    Ok(registry_request(
                                                        registry,
                                                        &ctx.root,
                                                        method,
                                                        catalog.as_mut(),
                                                    ))
                                                }
                                            })?;
                                        if reconcile_receipt {
                                            // Preserve a durable receipt for the earlier mutation.
                                            return Ok(finalize_catalog_response(response, || {
                                                catalog.as_ref().map_or(Ok(()), |native| {
                                                    native.reconcile(registry)
                                                })
                                            }));
                                        }
                                        Ok(if Instant::now() >= deadline {
                                            ControlResponse::registry_busy()
                                        } else {
                                            response
                                        })
                                    })
                                    .unwrap_or_else(|error| {
                                        registry_error_response(&ctx.root, operation, &error, true)
                                    });
                            }
                            let response = under_look(registry, look.as_ref(), |registry| {
                                registry_request(registry, &ctx.root, method, catalog.as_mut())
                            });
                            if changes_catalog {
                                finalize_catalog_response(response, || match catalog.as_ref() {
                                    Some(native) => native.reconcile(registry),
                                    None => Ok(()),
                                })
                            } else {
                                // A native job or watch receipt is settled by its own owner.
                                response
                            }
                        },
                    )
                }
                Err(error) => ControlResponse::Failure {
                    code: registry_failure_code(error, "registry_unavailable").into(),
                },
            },
        };
        if source_changed {
            ctx.source.changed();
        }
        // Accepted plan and catalog work prevent idle exit before the next
        // maintenance turn, even if the caller no longer awaits its reply.
        if plan_changed
            || catalog
                .as_ref()
                .is_some_and(CatalogRuntime::pending_cleanup)
        {
            ctx.plans.store(true, Ordering::Release);
        }
        if plan_changed {
            self.plan_changed();
        }
        ctx.active.fetch_sub(1, Ordering::AcqRel);
        let _ = reply.send(response);
    }
}

impl Management {
    pub(crate) fn start_with_catalog(
        root: PathBuf,
        instance: Incarnation,
        source: airk_supervisor::source_supervisor::SourceWake,
        log: airk_host::service_logs::Log,
        ownership: Arc<airk_store::service::ServiceLease>,
        catalog_binding: Option<CatalogBinding>,
        #[cfg(test)] before_first_maintenance: Option<Box<dyn FnOnce() + Send>>,
    ) -> Result<Self> {
        let strict_catalog = catalog_binding.is_some();
        let eyes = (catalog_binding.as_ref()).map(|binding| binding.eyes.clone());
        let supervisor_control = (catalog_binding.as_ref()).map(|binding| binding.control.clone());
        let (sender, receiver) = mailbox::channel(32);
        let pending = Arc::new(AtomicUsize::new(0));
        let missing = Arc::new(AtomicUsize::new(0));
        let accepted_missing = missing.clone();
        let active = pending.clone();
        let plans = Arc::new(AtomicBool::new(true));
        let runnable_plans = plans.clone();
        let unread = Arc::new(AtomicBool::new(true));
        let unread_work = unread.clone();
        let checkpoint_pause = Arc::new(AtomicBool::new(false));
        let checkpoint_observed = Arc::new(AtomicBool::new(false));
        let checkpoint_freeze = checkpoint_pause.clone();
        let checkpoint_ack = checkpoint_observed.clone();
        let recovery_fenced = airk_host::checkpoint_fence::admission_closed(&root)?;
        let registry_root = root.clone();
        let bootstrap_deadline = Instant::now() + Duration::from_secs(30);
        let (ready, initialized) = sync_channel::<Result<()>>(1);
        let thread = std::thread::Builder::new()
            .name("airk-registry".into())
            .spawn(move || {
                let _ownership = ownership;
                let (registry, catalog, bootstrap) = match catalog_binding {
                    Some(CatalogBinding {
                        gate,
                        control,
                        mut registry,
                        eyes: _,
                        on_missing_retired,
                    }) => {
                        let result = registry.with_busy_deadline(
                            bootstrap_deadline - Duration::from_millis(500),
                            |registry| {
                                CatalogRuntime::initialize(
                                    gate,
                                    control,
                                    registry,
                                    source.clone(),
                                    on_missing_retired,
                                )
                            },
                        );
                        match result {
                            Ok(native) => (Ok(registry), Some(native), Ok(())),
                            Err(error) => (
                                Ok(registry),
                                None,
                                Err(error.context("catalog_bootstrap_unavailable")),
                            ),
                        }
                    }
                    None => {
                        let registry =
                            ServiceRegistry::open(&root, instance).and_then(|mut registry| {
                                let damaged = registry
                                    .record_service_instance_with_audit_diagnostics(
                                        &_ownership,
                                        instance,
                                    )?;
                                for (project, detail) in damaged {
                                    let _ = airk_host::service_logs::record_service_error(
                                        &root,
                                        "automatic_audit_schedule_damaged",
                                        "automatic_audit_schedule_damaged",
                                        &anyhow::anyhow!(
                                            "project {project} automatic check schedule damaged: {detail}"
                                        ),
                                    );
                                }
                                airk_host::install_layout::record_registry_root(
                                    &_ownership,
                                    registry.incarnation()?,
                                )?;
                                Ok(registry)
                            });
                        (registry, None, Ok(()))
                    }
                };
                let actor = actor::Actor {
                    receiver,
                    observations: observation::SavedObservations::new(
                        &registry,
                        catalog.as_ref(),
                        instance,
                    ),
                    context: maintenance::Context {
                        root,
                        ownership: _ownership,
                        source,
                        log,
                        active,
                        missing: accepted_missing,
                        plans: runnable_plans,
                        unread: unread_work,
                    },
                    checkpoint_freeze,
                    checkpoint_ack,
                    recovery_fenced,
                };
                actor.run(
                    maintenance::RegistryOwner::new(registry, catalog, instance),
                    |available| {
                        let result = if available {
                            bootstrap
                        } else {
                            Err(anyhow::anyhow!("registry_maintenance_unavailable"))
                        };
                        let _ = ready.send(result);
                    },
                    #[cfg(test)]
                    before_first_maintenance,
                );
            })?;
        let management = Self {
            root: registry_root,
            eyes,
            supervisor_control,
            stop_wait_budget: AUTOMATIC_CHECK_STOP_WAIT,
            checkpoint_pause,
            checkpoint_observed,
            sender: Some(Arc::new(sender)),
            thread: Some(thread),
            pending,
            plans,
            unread,
            missing,
        };
        if strict_catalog {
            initialized
                .recv_timeout(bootstrap_deadline.saturating_duration_since(Instant::now()))
                .context("catalog_bootstrap_unknown")??;
        } else if let Ok(Err(error)) = initialized.recv_timeout(Duration::from_secs(5)) {
            return Err(error);
        }
        Ok(management)
    }

    /// Look at the registered directories that a call depends on, before the call
    /// goes to the owner of the registry. That owner and the supervisor serve
    /// every other command and connection, so neither of them waits for a drive.
    ///
    /// `ask` reads the saved registry and names what the call will ask. The call
    /// checks in its own transaction that the rows still ask only that.
    async fn look_ahead(
        &self,
        deadline: Instant,
        ask: impl Fn(&ServiceRegistry) -> Result<()> + Send + Sync + 'static,
    ) -> Result<Look> {
        self.look_ahead_with(deadline, ask)
            .await
            .map(|(look, _)| look)
    }

    async fn look_ahead_with<T: Send + 'static>(
        &self,
        deadline: Instant,
        ask: impl Fn(&ServiceRegistry) -> Result<T> + Send + Sync + 'static,
    ) -> Result<(Look, Option<T>)> {
        let Some(eyes) = &self.eyes else {
            return Ok((Look::default(), None));
        };
        let ask = Arc::new(ask);
        let seen = look::looking(eyes, deadline, |look| {
            let (root, ask) = (self.root.clone(), Arc::clone(&ask));
            async move {
                tokio::task::spawn_blocking(move || {
                    let answer = ServiceRegistry::with_saved_before(
                        &root,
                        Some(deadline),
                        None,
                        |registry| registry.with_look(&look, |registry| ask(registry)),
                    )?;
                    Ok((look, Some(answer)))
                })
                .await?
            }
        })
        .await;
        match seen {
            // The call itself says what is wrong with it or with the registry.
            Err(error) if !airk_store::service::registry::source_scope_retryable(&error) => {
                Ok((Look::default(), None))
            }
            seen => seen,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_stop_wait_budget(mut self, budget: Duration) -> Self {
        self.stop_wait_budget = budget;
        self
    }

    async fn clear_automatic_audit_suspension(&self, project: ProjectBinding) {
        self.clear_automatic_audit_suspension_within(project, Duration::from_secs(1))
            .await;
    }

    async fn clear_automatic_audit_suspension_within(
        &self,
        project: ProjectBinding,
        budget: Duration,
    ) {
        let Ok(now_ms) = unix_ms_now() else {
            return;
        };
        let deadline = Instant::now() + budget;
        let _ = self
            .request_in_process(deadline, |reply| Envelope::ClearAutomaticAuditSuspension {
                project,
                now_ms,
                deadline,
                reply,
            })
            .await;
    }

    /// Before applying a folder change (`ChangeIndexPolicy` or
    /// `BeginIndexSourceChange`), yield any running automatic check and wait
    /// asynchronously (off the metadata actor thread) up to `stop_wait_budget`
    /// for it to stop at a safe point.
    async fn preempt_folder_change_automatic_check(
        &self,
        index_id: airk_core::index_catalog::IndexId,
        caller: Incarnation,
        key: airk_core::service::RequestKey,
        expected_catalog_revision: Option<airk_core::index_catalog::CatalogRevision>,
        effect_check: Option<&airk_https::admin_plane::NativeDispatchCheck>,
    ) -> std::result::Result<Option<ProjectBinding>, Box<ControlResponse>> {
        if let Some(refusal) = effect_refusal(effect_check) {
            return Err(Box::new(refusal));
        }
        let now_ms = unix_ms_now().unwrap_or(0);
        let preempt = self
            .request_in_process(Instant::now() + Duration::from_secs(3), |reply| {
                Envelope::PreemptAutomaticAudit {
                    index_id,
                    caller,
                    key,
                    expected_catalog_revision,
                    now_ms,
                    suspend_ms: airk_store::service::registry::APPLY_SUSPEND_MS,
                    reply,
                }
            })
            .await;
        let (project, job) = match preempt {
            Ok(PreemptStep::SavedReplay) => return Ok(None),
            Ok(PreemptStep::Ready { project }) => return Ok(project),
            Ok(PreemptStep::Stopping { project, job }) => (project, job),
            Err(error) => {
                if let Some(busy) =
                    error.downcast_ref::<airk_core::catalog_source_change::SourceChangeBusy>()
                {
                    return Err(Box::new(ControlResponse::SourceChangeBusy {
                        code: "source_change_jobs_pending".into(),
                        busy: busy.clone(),
                    }));
                }
                let text = error.to_string();
                if text == "runtime_upgrade_in_progress"
                    || text == "registry_unavailable"
                    || text
                        == airk_store::service::registry::catalog::RegistrySchemaUnsupported::CODE
                {
                    return Err(Box::new(ControlResponse::Failure { code: text }));
                }
                if error
                    .downcast_ref::<airk_supervisor::project_supervisor::ConnectionSetupPending>()
                    .is_some()
                    || airk_store::service::registry::is_sqlite_contention(&error)
                {
                    return Err(Box::new(ControlResponse::Failure {
                        code: "registry_busy".into(),
                    }));
                }
                // Fail closed: an unexpected error while checking or yielding
                // automatic checks must refuse the change rather than bypassing
                // the wait.
                return Err(Box::new(failure_response(&error, false)));
            }
        };
        if let Some(control) = &self.supervisor_control {
            control.wake_work_control(project);
        }
        let last_seen_job = airk_core::catalog_source_change::BlockingJob {
            id: job,
            kind: airk_core::service::JobKind::Verify,
            state: airk_core::service::JobState::Running,
            automatic: true,
            work: Some(airk_core::service_progress::JobWork::Checking),
            can_stop: Some(true),
        };
        #[cfg(test)]
        notify_before_stop_wait_poll();
        let stop_deadline = tokio::time::Instant::now() + self.stop_wait_budget;
        let std_deadline = Instant::now() + self.stop_wait_budget;
        loop {
            if let Some(refusal) = effect_refusal(effect_check) {
                self.clear_automatic_audit_suspension_within(project, Duration::from_millis(200))
                    .await;
                return Err(Box::new(refusal));
            }
            if tokio::time::Instant::now() >= stop_deadline {
                break;
            }
            let root = self.root.clone();
            let poll = tokio::task::spawn_blocking(move || {
                let result = ServiceRegistry::with_saved_before(
                    &root,
                    Some(std_deadline),
                    None,
                    |registry| registry.observe_yielding_automatic_audit(index_id, project, job),
                );
                #[cfg(test)]
                notify_stop_wait_poll_result(&result);
                result
            });
            let Ok(observed) = tokio::time::timeout_at(stop_deadline, poll).await else {
                break;
            };
            match observed {
                Ok(Ok(airk_store::service::registry::YieldAuditObservation::Settled)) => {
                    return Ok(Some(project));
                }
                Ok(Ok(airk_store::service::registry::YieldAuditObservation::Blocked(busy))) => {
                    self.clear_automatic_audit_suspension_within(
                        project,
                        Duration::from_millis(200),
                    )
                    .await;
                    return Err(Box::new(ControlResponse::SourceChangeBusy {
                        code: "source_change_jobs_pending".into(),
                        busy,
                    }));
                }
                Ok(Ok(airk_store::service::registry::YieldAuditObservation::StillRunning))
                | Ok(Err(_))
                | Err(_) => {}
            }
            let now = tokio::time::Instant::now();
            if now >= stop_deadline {
                break;
            }
            tokio::time::sleep(
                AUTOMATIC_CHECK_STOP_POLL.min(stop_deadline.saturating_duration_since(now)),
            )
            .await;
        }
        self.clear_automatic_audit_suspension_within(project, Duration::from_millis(200))
            .await;
        let busy = airk_core::catalog_source_change::SourceChangeBusy {
            index_id,
            pending_jobs: 0,
            running_jobs: 1,
            jobs: vec![last_seen_job],
            jobs_truncated: false,
            automatic_check_stop_timed_out: true,
        };
        Err(Box::new(ControlResponse::SourceChangeBusy {
            code: "source_change_jobs_pending".into(),
            busy,
        }))
    }

    pub async fn request(&self, method: ControlMethod) -> ControlResponse {
        self.request_guarded(method, None).await
    }
    pub(crate) async fn request_guarded(
        &self,
        method: ControlMethod,
        effect_check: Option<airk_https::admin_plane::NativeDispatchCheck>,
    ) -> ControlResponse {
        self.request_guarded_with_look(method, effect_check, None)
            .await
    }

    pub(crate) async fn request_guarded_with_look(
        &self,
        method: ControlMethod,
        effect_check: Option<airk_https::admin_plane::NativeDispatchCheck>,
        capture: Option<&mut Option<(Look, CatalogClock)>>,
    ) -> ControlResponse {
        let suspended_project = match &method {
            ControlMethod::CatalogApply { request, .. } => match &request.operation {
                airk_core::catalog_management::CatalogOperation::ChangeIndexPolicy {
                    id, ..
                }
                | airk_core::catalog_management::CatalogOperation::BeginIndexSourceChange {
                    id,
                    ..
                } => match self
                    .preempt_folder_change_automatic_check(
                        *id,
                        request.caller,
                        request.key.clone(),
                        Some(request.expected_catalog_revision),
                        effect_check.as_ref(),
                    )
                    .await
                {
                    Ok(project) => project,
                    Err(response) => return *response,
                },
                _ => None,
            },
            _ => None,
        };
        let is_cancel = matches!(method, ControlMethod::Cancel { .. });
        let observation = method.is_registry_observation();
        let timeout = if observation {
            airk_core::service::REGISTRY_OBSERVATION_REPLY_BUDGET
        } else {
            Duration::from_secs(3)
        };
        let started = tokio::time::Instant::now();
        // Nothing has been asked of the registry.
        let busy = || {
            if observation {
                ControlResponse::registry_busy()
            } else {
                ControlResponse::Failure {
                    code: "registry_busy".into(),
                }
            }
        };
        let (look, exclusions_at) = match &method {
            ControlMethod::CatalogPage { request }
                if request.kind == airk_core::catalog_management::CatalogKind::Memberships
                    && request.project_id.is_some() =>
            {
                let request = request.clone();
                let until = (started + timeout * 2 / 3).into_std();
                match self
                    .look_ahead_with(until, move |registry| {
                        let (page, has_exclusions) =
                            registry.catalog_live_group_page_with_exclusion_presence(&request)?;
                        Ok(has_exclusions.then_some(CatalogClock {
                            namespace: page.namespace,
                            revision: page.revision,
                        }))
                    })
                    .await
                {
                    Ok((look, clock)) => (Some(look), clock.flatten()),
                    Err(_) => {
                        if let Some(project) = suspended_project {
                            self.clear_automatic_audit_suspension(project).await;
                        }
                        return busy();
                    }
                }
            }
            ControlMethod::CatalogPreview { request }
            | ControlMethod::CatalogApply { request, .. }
                if request.operation.enables_agents().is_some() =>
            {
                let reuse_saved = matches!(method, ControlMethod::CatalogApply { .. });
                let request = request.clone();
                // The rest of the time is for the change itself.
                let until = (started + timeout * 2 / 3).into_std();
                match self
                    .look_ahead(until, move |registry| {
                        registry.require_request_look(&request, reuse_saved)
                    })
                    .await
                {
                    Ok(look) => (Some(look), None),
                    Err(_) => {
                        if let Some(project) = suspended_project {
                            self.clear_automatic_audit_suspension(project).await;
                        }
                        return busy();
                    }
                }
            }
            _ => (None, None),
        };
        if let (Some(capture), Some(look), Some(clock)) = (capture, &look, exclusions_at) {
            *capture = Some((look.clone(), clock));
        }
        let (sender, receiver) = oneshot::channel();
        let reply = ManagementReply::Control(sender);
        let envelope = match look {
            Some(look) => Envelope::Looked(Box::new(method), look, reply, effect_check),
            None => Envelope::Request(Box::new(method), reply, effect_check),
        };
        self.pending.fetch_add(1, Ordering::AcqRel);
        if self
            .sender
            .as_ref()
            .is_none_or(|queue| queue.try_send(envelope).is_err())
        {
            self.pending.fetch_sub(1, Ordering::AcqRel);
            if let Some(project) = suspended_project {
                self.clear_automatic_audit_suspension(project).await;
            }
            return busy();
        }
        let response = match tokio::time::timeout_at(started + timeout, receiver).await {
            Ok(Ok(response)) => response,
            _ if observation => ControlResponse::registry_busy(),
            _ => ControlResponse::Failure {
                code: REGISTRY_OUTCOME_UNKNOWN.into(),
            },
        };
        if let Some(project) = suspended_project
            && !matches!(response, ControlResponse::CatalogApplied { .. })
        {
            self.clear_automatic_audit_suspension(project).await;
        }
        if is_cancel
            && let ControlResponse::Job { job } = &response
            && let Some(control) = &self.supervisor_control
        {
            control.wake_work_control(job.project);
        }
        response
    }
    pub(crate) async fn request_administrative_read(
        &self,
        project: ProjectBinding,
        deadline: Instant,
    ) -> Result<airk_supervisor::project_supervisor::NativeAdministrativeRead> {
        use airk_supervisor::project_supervisor::{ConnectionSetupPending, ResidentRead};
        let budget = deadline.saturating_duration_since(Instant::now());
        anyhow::ensure!(
            !budget.is_zero(),
            "native administrative admission deadline expired"
        );
        let read = ResidentRead::new(budget);
        loop {
            let demand = read.demand();
            let result = self
                .request_in_process(deadline, |reply| {
                    Envelope::AdministrativeRead(project, demand.clone(), reply)
                })
                .await;
            if matches!(
                result.as_ref().err().and_then(|error| error.downcast_ref()),
                Some(ConnectionSetupPending::Queue | ConnectionSetupPending::Draining)
            ) {
                demand.withdraw();
            }
            match result {
                Err(error)
                    if matches!(
                        error.downcast_ref(),
                        Some(
                            ConnectionSetupPending::Draining
                                | ConnectionSetupPending::Queue
                                | ConnectionSetupPending::ResidentTurn
                                | ConnectionSetupPending::ResidentCap { .. }
                                | ConnectionSetupPending::ResidentMemoryReclaim
                        )
                    ) =>
                {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(error);
                    }
                    // The caller owns the wait. The management actor can
                    // serve other requests while the old owner is reaped.
                    tokio::time::sleep(left.min(Duration::from_millis(100))).await;
                    if Instant::now() >= deadline {
                        return Err(error);
                    }
                }
                result => return result,
            }
        }
    }
    /// U105: the service's own open-read handler admits one whole index in
    /// process; the result is consumed only by `take_in_process`.
    pub(crate) async fn connect_open(
        &self,
        request: airk_catalog_control::catalog_authority::OpenConnectRequest,
        demand: airk_supervisor::project_supervisor::ResidentDemand,
    ) -> Result<airk_supervisor::project_supervisor::ScopedConnectionDelivery> {
        let deadline = Instant::now() + CONNECTION_BUDGET;
        let look = if request.needs_look() {
            let asked = request.clone();
            self.look_ahead(deadline, move |registry| asked.require_look(registry))
                .await?
        } else {
            Look::default()
        };
        self.request_in_process(deadline, |sender| {
            Envelope::Open(Box::new(request), look, demand, sender)
        })
        .await
    }
    pub(crate) async fn reconcile_catalog(&self, deadline: Instant) -> Result<()> {
        self.request_in_process(deadline, Envelope::ReconcileCatalog)
            .await
    }

    async fn request_in_process<T>(
        &self,
        deadline: Instant,
        envelope: impl FnOnce(oneshot::Sender<Result<T>>) -> Envelope,
    ) -> Result<T> {
        let (sender, receiver) = oneshot::channel();
        self.pending.fetch_add(1, Ordering::AcqRel);
        let sent = self
            .sender
            .as_ref()
            .map(|queue| queue.try_send(envelope(sender)));
        match sent {
            Some(Ok(())) => {}
            Some(Err(std::sync::mpsc::TrySendError::Full(_))) => {
                self.pending.fetch_sub(1, Ordering::AcqRel);
                return Err(
                    airk_supervisor::project_supervisor::ConnectionSetupPending::Queue.into(),
                );
            }
            _ => {
                self.pending.fetch_sub(1, Ordering::AcqRel);
                anyhow::bail!("catalog_connection_owner_closed");
            }
        }
        tokio::time::timeout_at(deadline.into(), receiver)
            .await
            .map_err(|_| {
                // No query has been sent, and a delivery that comes later is
                // dropped, so the connection may be asked for again.
                anyhow::Error::new(airk_store::service::registry::SavedScopeExpired)
                    .context("catalog_connection_outcome_unknown")
            })?
            .map_err(|_| anyhow::anyhow!("catalog_connection_owner_closed"))?
    }
    pub(crate) fn begin_checkpoint_freeze(&self) {
        self.checkpoint_pause.store(true, Ordering::Release);
    }
    pub(crate) fn checkpoint_observed(&self) -> bool {
        self.checkpoint_observed.load(Ordering::Acquire)
    }
    /// A maintenance turn looks for work and reports what it finds when it ends.
    /// Until then only the work that was known before it counts.
    pub fn activity(&self) -> Activity {
        // In the opposite order of the reports: a request saves its plan before
        // it settles, and a turn reports its plans before it ends.
        let pending = self.pending.load(Ordering::Acquire) != 0;
        let unread = self.unread.load(Ordering::Acquire);
        if pending || self.plans.load(Ordering::Acquire) {
            Activity::Working
        } else if unread {
            Activity::Unknown
        } else {
            Activity::Idle
        }
    }
    pub fn can_idle_exit(&self) -> bool {
        self.activity() == Activity::Idle
    }
    pub(crate) fn missing_reporter(
        &self,
    ) -> Arc<dyn airk_supervisor::source_supervisor::MissingSourceReporter> {
        Arc::new(MissingReporter {
            sender: self.sender.as_ref().map(Arc::downgrade).unwrap_or_default(),
            pending: self.pending.clone(),
            missing: self.missing.clone(),
        })
    }
    pub(crate) fn oversized_reporter(
        &self,
    ) -> Arc<dyn airk_supervisor::project_supervisor::OversizedIndexReporter> {
        Arc::new(oversized::Reporter {
            sender: self.sender.as_ref().map(Arc::downgrade).unwrap_or_default(),
            pending: self.pending.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The typed refusal of another registry format keeps its own code through
    /// every management reply; other open failures keep the generic code.
    #[test]
    fn a_registry_of_another_format_keeps_its_typed_code() {
        let retired = anyhow::Error::new(
            airk_store::service::registry::catalog::RegistrySchemaUnsupported { found: 13 },
        )
        .context("open service registry");
        assert_eq!(
            registry_failure_code(&retired, "registry_unavailable"),
            "service_registry_schema_unsupported"
        );
        assert_eq!(
            registry_failure_code(&anyhow::anyhow!("damaged"), "registry_unavailable"),
            "registry_unavailable"
        );
    }
    use airk_core::{
        identity::Incarnation,
        service::ProjectRegistration,
        service_console::{MAX_PAGE_BYTES, ObservationKind},
    };

    #[test]
    fn frozen_metadata_receive_retains_unexecuted_refusal_after_recovery_fence_release()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().canonicalize()?.join("control");
        crate::local_ipc::prepare_root(&root)?;
        let operation = Incarnation::from_bytes([146; 16]);
        crate::service_runtime::checkpoint::arm_recovery(
            &root,
            operation,
            airk_core::identity::Sha256Digest::from_bytes([147; 32]),
        )?;
        // The real actor samples this before entering its frozen receive.
        assert!(airk_host::checkpoint_fence::admission_closed(&root)?);
        let (sender, receiver) = mailbox::channel(1);
        let (reply, response) = oneshot::channel();
        let observed = AtomicBool::new(false);
        let active = AtomicUsize::new(1);
        let missing = AtomicUsize::new(0);
        assert!(receive_checkpoint_frozen(
            &receiver,
            &observed,
            &active,
            &missing,
            || {
                assert!(observed.load(Ordering::Acquire));
                // Inject release strictly after the frozen observation and
                // submit the epoch strictly after durable fence removal. No
                // clock scheduling, process startup or mutation retry is used.
                crate::service_runtime::checkpoint::settle(&root, operation).unwrap();
                assert!(!airk_host::checkpoint_fence::admission_closed(&root).unwrap());
                assert!(
                    sender
                        .try_send(Envelope::Request(
                            Box::new(ControlMethod::RequestEpoch),
                            ManagementReply::Control(reply),
                            None,
                        ))
                        .is_ok()
                );
            },
        ));
        assert_eq!(
            serde_json::to_value(response.blocking_recv()?)?,
            serde_json::json!({"status":"failure","code":"runtime_upgrade_in_progress"})
        );
        assert_eq!(active.load(Ordering::Acquire), 0);
        assert_eq!(missing.load(Ordering::Acquire), 0);
        assert!(!observed.load(Ordering::Acquire));
        assert!(!root.join("service-1.4.sqlite3").exists());
        Ok(())
    }

    #[test]
    fn catalog_reads_do_not_activate_legacy_registry() -> Result<()> {
        use airk_core::catalog_management::{CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES};
        let root = airk_host::test_support::tempdir()?;
        let mut registry = ServiceRegistry::open(root.path(), Incarnation::from_bytes([18; 16]))?;
        let response = execute_request(
            &mut registry,
            ControlMethod::CatalogPage {
                request: CatalogPageRequest {
                    kind: CatalogKind::Projects,
                    index_id: None,
                    project_id: None,
                    after: None,
                    expected_catalog_revision: None,
                    limit: 1,
                    max_bytes: MAX_PAGE_BYTES,
                },
            },
        );
        assert!(matches!(response, ControlResponse::Failure { .. }));
        assert!(registry.catalog_state()?.is_none());
        Ok(())
    }

    #[test]
    fn a_change_that_could_not_start_to_write_may_be_sent_again() {
        use airk_catalog_control::catalog_coordinator::CatalogApplyRejectedNoEffects;
        use airk_core::catalog_fences::FencePrepareRejected;
        for (cause, rejected, expected) in [
            (
                rusqlite::ffi::SQLITE_BUSY,
                FencePrepareRejected::NotStarted,
                "registry_busy",
            ),
            (
                rusqlite::ffi::SQLITE_FULL,
                FencePrepareRejected::NotStarted,
                "catalog_preparation_rejected",
            ),
            (
                rusqlite::ffi::SQLITE_BUSY,
                FencePrepareRejected::Capacity,
                "catalog_preparation_rejected",
            ),
        ] {
            let cause = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(cause), None);
            let error = anyhow::Error::from(cause)
                .context(rejected)
                .context(CatalogApplyRejectedNoEffects);
            let answer = failure_response(&error, false);
            assert!(matches!(answer, ControlResponse::Failure { code } if code == expected));
        }
    }

    #[test]
    fn registry_read_contention_preserves_receipts_and_other_failures() -> Result<()> {
        use airk_core::service::{JobKind, RequestKey};
        for code in [
            rusqlite::ffi::SQLITE_CORRUPT,
            rusqlite::ffi::SQLITE_IOERR,
            rusqlite::ffi::SQLITE_CONSTRAINT,
            rusqlite::ffi::SQLITE_FULL,
        ] {
            let error =
                rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None).into();
            assert!(!airk_store::service::registry::is_read_contention(&error));
            assert!(matches!(failure_response(&error, false),
                ControlResponse::Failure { code } if code == "invalid_registry_request"));
        }
        // The source-review adapter can contend with the collection writer
        // before reaching SQL. Retry remains limited to an established read.
        let locks = airk_host::test_support::tempdir()?;
        let file = std::fs::File::create(locks.path().join("native-writer"))?;
        file.try_lock()?;
        let second = std::fs::File::open(locks.path().join("native-writer"))?;
        let error = second.try_lock().unwrap_err();
        assert!(
            matches!(failure_response(&anyhow::Error::new(error), true), ControlResponse::Retry(retry) if retry.code == "registry_busy" && retry.retry_after_ms.get() == 100)
        );
        let error = second.try_lock().unwrap_err();
        assert!(
            matches!(failure_response(&anyhow::Error::new(error),false),ControlResponse::Failure{code} if code=="invalid_registry_request")
        );
        assert!(
            matches!(failure_response(&std::io::Error::from(std::io::ErrorKind::PermissionDenied).into(),true),ControlResponse::Failure{code} if code=="invalid_registry_request")
        );
        // An index with an exclusion policy keeps its folders, and the page names the reason (UT-029).
        let fixed = anyhow::Error::new(
            airk_store::service::registry::catalog::source_change::SourceFoldersFixed,
        )
        .context("canonical native source draft preview");
        assert!(
            matches!(failure_response(&fixed, false), ControlResponse::Failure { code } if code == "source_folders_fixed_by_exclusion")
        );
        for (error, expected) in [
            (
                anyhow::Error::new(airk_core::group_rules::GroupRulesRefused::NoInclusion),
                "group_rules_refused",
            ),
            (
                anyhow::Error::new(airk_core::agent_availability::AvailabilityRefused::Exclusions),
                "agent_availability_refused",
            ),
        ] {
            assert!(
                matches!(failure_response(&error.context("catalog change"), false), ControlResponse::Failure { code } if code == expected)
            );
        }
        // Adding a folder inside the installation names the overlap, in the
        // review and in a commit whose preparation was rejected.
        for error in [
            anyhow::Error::new(airk_store::service::registry::SourceBoundary)
                .context("canonical native source draft preview"),
            anyhow::Error::new(airk_store::service::registry::SourceBoundary)
                .context(airk_catalog_control::catalog_coordinator::CatalogApplyRejectedNoEffects),
        ] {
            assert!(
                matches!(failure_response(&error, false), ControlResponse::Failure { code } if code == "index_setup_paths_overlap")
            );
        }
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        crate::local_ipc::prepare_root(&root)?;
        let caller = Incarnation::from_bytes([92; 16]);
        let mut registry = ServiceRegistry::open(&root, caller)?;
        let project = ProjectRegistration::new(
            owner.path().join("source").to_str().unwrap().into(),
            owner.path().join("data").to_str().unwrap().into(),
            "read-contention".into(),
        )?;
        registry.register(&project)?;
        let (namespace, epoch) = registry.request_epoch()?;
        let job = registry.enqueue(
            project.binding,
            caller,
            &RequestKey {
                namespace,
                epoch,
                nonce: caller,
            },
            JobKind::Inspect,
        )?;
        let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
        sql.execute_batch("BEGIN EXCLUSIVE")?;
        let error = execute(&mut registry, ControlMethod::Job { id: job.id })
            .err()
            .expect("held registry must block a read");
        assert!(airk_store::service::registry::is_read_contention(&error));
        assert!(
            matches!(execute_request(&mut registry, ControlMethod::Job { id: job.id }),
            ControlResponse::Retry(retry) if retry.code == "registry_busy" && retry.retry_after_ms.get() == 100)
        );
        // A contended write has the same refusal as a full mailbox, without
        // the observation's native retry delay.
        for method in [
            ControlMethod::RequestEpoch,
            ControlMethod::Pause {
                project: project.binding,
                paused: true,
            },
            ControlMethod::CancelPending { id: job.id },
        ] {
            let operation = serde_json::to_value(&method)?;
            let blocked = registry_request(&mut registry, &root, method, None);
            assert_eq!(
                serde_json::to_value(blocked)?,
                serde_json::json!({"status": "failure", "code": "registry_busy"}),
                "{operation}"
            );
        }
        sql.execute_batch("ROLLBACK")?;
        assert_eq!(registry.saved_request_epoch()?, (namespace, epoch));
        let ControlResponse::Job { job: observed } =
            execute_request(&mut registry, ControlMethod::Job { id: job.id })
        else {
            panic!("same receipt unavailable after releasing the registry")
        };
        assert_eq!(observed.id, job.id);
        assert_eq!(observed.attempts, 0);
        assert!(!registry.get(project.binding)?.paused);

        // A writer can block the reply read after the original write commits.
        // Returning registry_busy here would let the native client replay it.
        registry.pause(project.binding, true)?;
        sql.execute_batch("BEGIN EXCLUSIVE")?;
        let response = reply_after_registry_write(
            registry
                .get(project.binding)
                .map(|project| ControlResponse::Registered { project }),
        )?;
        assert_eq!(
            serde_json::to_value(response)?,
            serde_json::json!({
                "status": "failure",
                "code": "registry_response_unknown_retry_with_key",
            })
        );
        sql.execute_batch("ROLLBACK")?;
        assert!(registry.get(project.binding)?.paused);

        // Incoherent stored state is still a failure, never retried as contention.
        sql.execute(
            "UPDATE service_jobs SET state='succeeded' WHERE id=?1",
            [job.id.to_string()],
        )?;
        assert!(
            matches!(execute_request(&mut registry, ControlMethod::Job { id: job.id }),
            ControlResponse::Failure { code } if code == "invalid_registry_request")
        );
        assert!(!owner.path().join("source").exists());
        assert!(!owner.path().join("data").exists());
        Ok(())
    }

    #[test]
    fn native_management_queued_cancel_deadline_and_session_end_prevent_first_effect() -> Result<()>
    {
        for refusal in [
            None,
            Some("admin_request_cancelled"),
            Some("admin_request_expired"),
            Some("admin_session_invalid"),
        ] {
            let owner = airk_host::test_support::tempdir()?;
            let root = owner.path().join("runtime");
            crate::local_ipc::prepare_root(&root)?;
            let caller = Incarnation::from_bytes([89; 16]);
            let mut registry = ServiceRegistry::open(&root, caller)?;
            let project = ProjectRegistration::new(
                owner.path().join("source").to_str().unwrap().into(),
                owner.path().join("data").to_str().unwrap().into(),
                "native-queued-guard".into(),
            )?;
            registry.register(&project)?;
            let binding = project.binding;
            let (sender, receiver) = mailbox::channel(2);
            let (observed, queued) = sync_channel(1);
            let (release, gate) = sync_channel(1);
            let (state, changed) = sync_channel(1);
            let pending = Arc::new(AtomicUsize::new(0));
            let active = pending.clone();
            let actor = std::thread::spawn(move || {
                let Envelope::Request(method, reply, check) =
                    receiver.recv_timeout(Duration::from_secs(15)).unwrap()
                else {
                    panic!("unexpected actor event");
                };
                observed.send(()).unwrap();
                gate.recv_timeout(Duration::from_secs(15)).unwrap();
                // Same production guard at actor entry, after its queue wait.
                let response = effect_refusal(check.as_ref())
                    .unwrap_or_else(|| execute_request(&mut registry, *method));
                active.fetch_sub(1, Ordering::AcqRel);
                let _ = reply.send(response);
                state.send(registry.get(binding).unwrap().paused).unwrap();
            });
            let management = Arc::new(Management {
                root: PathBuf::new(),
                eyes: Some(look::eyes_here()),
                supervisor_control: None,
                stop_wait_budget: AUTOMATIC_CHECK_STOP_WAIT,
                checkpoint_pause: Arc::new(AtomicBool::new(false)),
                checkpoint_observed: Arc::new(AtomicBool::new(false)),
                sender: Some(Arc::new(sender)),
                thread: Some(actor),
                pending,
                plans: Arc::new(AtomicBool::new(false)),
                unread: Arc::new(AtomicBool::new(false)),
                missing: Arc::new(AtomicUsize::new(0)),
            });
            let valid = Arc::new(AtomicBool::new(true));
            let validity = valid.clone();
            let check: airk_https::admin_plane::NativeDispatchCheck = Arc::new(move || {
                if validity.load(Ordering::Acquire) {
                    Ok(())
                } else {
                    Err(refusal.unwrap())
                }
            });
            let client = management.clone();
            let task = std::thread::spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(client.request_guarded(
                        ControlMethod::Pause {
                            project: binding,
                            paused: true,
                        },
                        Some(check),
                    ))
            });
            queued.recv_timeout(Duration::from_secs(15))?;
            if refusal.is_some() {
                valid.store(false, Ordering::Release);
            }
            release.send(())?;
            let response = task.join().unwrap();
            if let Some(code) = refusal {
                assert_eq!(
                    serde_json::to_value(response)?,
                    serde_json::json!({"status":"failure","code":code})
                );
            } else {
                assert!(
                    matches!(response,ControlResponse::Registered { project } if project.registration.binding == binding && project.paused)
                );
            }
            assert_eq!(
                changed.recv_timeout(Duration::from_secs(15))?,
                refusal.is_none()
            );
            assert_eq!(management.pending.load(Ordering::Acquire), 0);
            drop(management);
        }
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn timed_out_job_status_reports_busy_without_releasing_queue_ownership() -> Result<()> {
        let (sender, receiver) = mailbox::channel(1);
        let management = Management {
            root: PathBuf::new(),
            eyes: Some(look::eyes_here()),
            supervisor_control: None,
            stop_wait_budget: AUTOMATIC_CHECK_STOP_WAIT,
            checkpoint_pause: Arc::new(AtomicBool::new(false)),
            checkpoint_observed: Arc::new(AtomicBool::new(false)),
            sender: Some(Arc::new(sender)),
            thread: None,
            pending: Arc::new(AtomicUsize::new(0)),
            plans: Arc::new(AtomicBool::new(false)),
            unread: Arc::new(AtomicBool::new(false)),
            missing: Arc::new(AtomicUsize::new(0)),
        };
        let id = airk_core::identity::Sha256Digest::from_bytes([171; 32]);

        // Leave the accepted request in the queue until its response deadline.
        // Tokio's paused clock makes this independent of the actor's speed.
        let response = management.request(ControlMethod::Job { id }).await;
        let Envelope::Request(method, reply, None) = receiver.try_recv()? else {
            panic!("the original status read was not retained");
        };
        let ControlMethod::Job { id: queued } = *method else {
            panic!("the queued request changed operation");
        };
        assert_eq!(queued, id);
        let ManagementReply::Control(reply) = reply;
        assert!(reply.is_closed());
        assert_eq!(management.pending.load(Ordering::Acquire), 1);
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            serde_json::to_value(response)?,
            serde_json::json!({"status":"retry","code":"registry_busy","retry_after_ms":100})
        );
        Ok(())
    }

    /// The registry owner looks for work about once a second for as long as the
    /// service runs. A service that called each look work could never end.
    #[test]
    fn a_maintenance_turn_that_finds_nothing_is_not_work() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        crate::local_ipc::prepare_root(&root)?;
        let instance = Incarnation::from_bytes([95; 16]);
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
        let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            root.clone(),
            instance,
            log.clone(),
        )?;
        let (entered, maintenance) = sync_channel(1);
        let (release, held) = sync_channel::<()>(1);
        let management = Management::start_with_catalog(
            root,
            instance,
            sources.wake_handle(),
            log,
            lease,
            None,
            Some(Box::new(move || {
                let _ = entered.send(());
                let _ = held.recv();
            })),
        )?;
        maintenance.recv_timeout(Duration::from_secs(30))?;
        // Before the first turn has read the plans, there may be some.
        assert_eq!(management.activity(), Activity::Working);
        release.send(())?;
        let until = Instant::now() + Duration::from_secs(30);
        let mut settled = false;
        let mut turns = 0;
        let mut before = Activity::Working;
        while turns < 8 {
            anyhow::ensure!(Instant::now() < until, "only {turns} maintenance turns ran");
            let now = management.activity();
            settled |= now == Activity::Idle;
            anyhow::ensure!(
                !settled || now != Activity::Working,
                "turn {turns} without any work was reported as work"
            );
            // While it runs, a turn still holds the end of the service back.
            turns += usize::from(settled && now == Activity::Unknown && before == Activity::Idle);
            before = now;
            std::thread::yield_now();
        }
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn held_registry_maintenance_serves_the_committed_job_and_discloses_a_real_store_lock()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        crate::local_ipc::prepare_root(&root)?;
        let instance = Incarnation::from_bytes([94; 16]);
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
        let mut observer = ServiceRegistry::open(&root, instance)?;
        let project = ProjectRegistration::new(
            owner.path().join("source").to_str().unwrap().into(),
            owner.path().join("data").to_str().unwrap().into(),
            "held-maintenance".into(),
        )?;
        observer.register(&project)?;
        let (namespace, epoch) = observer.request_epoch()?;
        let committed = observer.enqueue(
            project.binding,
            instance,
            &airk_core::service::RequestKey {
                namespace,
                epoch,
                nonce: instance,
            },
            airk_core::service::JobKind::Inspect,
        )?;
        let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            root.clone(),
            instance,
            log.clone(),
        )?;
        let (entered, maintenance) = sync_channel(1);
        let (release, held) = sync_channel(1);
        let (start_lock, requested) = sync_channel(1);
        let (lock_ready, locked) = sync_channel(1);
        let (end_lock, unlock) = sync_channel(1);
        let (released_lock, released) = sync_channel(1);
        let lock_path = root.join("service-1.4.sqlite3");
        let management = Management::start_with_catalog(
            root.clone(),
            instance,
            sources.wake_handle(),
            log,
            lease,
            None,
            Some(Box::new(move || {
                let _ = entered.send(());
                if requested.recv().is_ok() {
                    let sql = rusqlite::Connection::open(lock_path).expect("maintenance registry");
                    sql.execute_batch("BEGIN EXCLUSIVE")
                        .expect("take maintenance lock");
                    let _ = lock_ready.send(());
                    let _ = unlock.recv();
                    sql.execute_batch("ROLLBACK")
                        .expect("release maintenance lock");
                    let _ = released_lock.send(());
                }
                let _ = held.recv();
            })),
        )?;
        // If an assertion unwinds, release the events before Management joins.
        let unblock_actor = release;
        let start_lock = start_lock;
        let end_lock = end_lock;
        maintenance.recv_timeout(Duration::from_secs(30))?;
        let pending = management.pending.clone();
        let id = committed.id;
        // Prove the committed row is readable while the maintenance gate
        // remains closed. The query has no competing SQLite write transaction.
        assert_eq!(
            serde_json::to_value(observer.job(id)?)?,
            serde_json::to_value(&committed)?
        );
        // Tokio must not advance its injected clock to the reply deadline while
        // the real, independent registry thread is servicing this read.
        let (completed, awaiting_io) = sync_channel::<()>(1);
        let io =
            tokio::task::spawn_blocking(move || awaiting_io.recv_timeout(Duration::from_secs(15)));
        let mutation_key = airk_core::service::RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([95; 16]),
        };
        let mut mutation = Box::pin(management.request(ControlMethod::Enqueue {
            project: project.binding,
            caller: instance,
            key: mutation_key.clone(),
            kind: airk_core::service::JobKind::Inspect,
        }));
        // Submit the mutation before the read. Its future has entered the real
        // mailbox when this poll returns Pending. Maintenance still owns writes.
        let submitted = std::future::poll_fn(|cx| {
            std::task::Poll::Ready(std::future::Future::poll(mutation.as_mut(), cx))
        })
        .await;
        assert!(submitted.is_pending());
        let virtual_start = tokio::time::Instant::now();
        let response = management.answer(ControlMethod::Job { id }).await;
        let expected = serde_json::to_value(ControlResponse::Job { job: committed })?;
        assert_eq!(
            serde_json::to_value(response)?,
            expected,
            "held maintenance must permit observation of the exact committed Job"
        );
        assert_eq!(tokio::time::Instant::now(), virtual_start);
        assert!(
            !management.can_idle_exit(),
            "maintenance still owns the service"
        );
        start_lock.send(())?;
        locked.recv_timeout(Duration::from_secs(15))?;
        let busy =
            serde_json::json!({"status":"retry","code":"registry_busy","retry_after_ms":100});
        let blocked = management.request(ControlMethod::Job { id }).await;
        assert_eq!(serde_json::to_value(&blocked)?, busy);
        // Usage writes have already admitted an inspection when their CLI
        // polls Job. The actual busy error from that read maps to the same
        // operator message as a refusal before a write starts.
        let line = airkctl::service::refusal(&blocked);
        assert_eq!(line.code, "registry_busy");
        assert_eq!(line.retry_after_ms, Some(100));
        assert_eq!(line.native.as_ref(), Some(&busy));
        assert_eq!(
            line.message,
            "AIRK is already handling other work. Wait for the current work to finish, then try again."
        );
        let page = management
            .request(ControlMethod::CatalogPage {
                request: airk_core::catalog_management::CatalogPageRequest {
                    kind: airk_core::catalog_management::CatalogKind::Projects,
                    index_id: None,
                    project_id: None,
                    after: None,
                    expected_catalog_revision: None,
                    limit: 32,
                    max_bytes: airk_core::catalog_management::MAX_PAGE_BYTES,
                },
            })
            .await;
        assert_eq!(serde_json::to_value(page)?, busy);
        let draft = management
            .request(ControlMethod::CatalogIndexSetupDraft {
                selection: airk_core::catalog_setup::IndexSetupSelection {
                    key: airk_core::service::RequestKey {
                        namespace,
                        epoch,
                        nonce: instance,
                    },
                    expected_catalog_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
                    name: "Held fixture draft".into(),
                    primary_root: project.root.clone(),
                    data_root: project.data_root.clone(),
                    collection: "held-maintenance".into(),
                    additional_roots: vec![],
                    setup_watch: false,
                    exclusions: vec![],
                    generated_files: None,
                },
            })
            .await;
        assert_eq!(serde_json::to_value(draft)?, busy);
        end_lock.send(())?;
        released.recv_timeout(Duration::from_secs(15))?;
        assert_eq!(
            serde_json::to_value(management.answer(ControlMethod::Job { id }).await)?,
            expected
        );
        assert_eq!(tokio::time::Instant::now(), virtual_start);
        completed.send(())?;
        io.await??;
        assert!(
            observer
                .request_receipt(instance, &mutation_key)?
                .0
                .is_none()
        );
        tokio::time::advance(Duration::from_secs(3)).await;
        assert_eq!(
            serde_json::to_value(mutation.await)?,
            serde_json::json!({"status":"failure","code":"registry_response_unknown_retry_with_key"})
        );
        assert!(
            observer
                .request_receipt(instance, &mutation_key)?
                .0
                .is_none()
        );

        // Shutdown retains the actual ServiceLease until the held turn returns.
        std::thread::scope(|scope| -> Result<()> {
            let (dropping, started) = sync_channel(1);
            let (finished, stopped) = sync_channel(1);
            let stop = scope.spawn(move || {
                dropping.send(()).unwrap();
                drop(management);
                finished.send(()).unwrap();
            });
            let unblock_actor = unblock_actor;
            started.recv_timeout(Duration::from_secs(15))?;
            assert!(airk_store::service::ServiceLease::acquire(&root).is_err());
            assert!(stopped.try_recv().is_err());
            unblock_actor.send(())?;
            stopped.recv_timeout(Duration::from_secs(15))?;
            stop.join().unwrap();
            Ok(())
        })?;
        let _new_owner = airk_store::service::ServiceLease::acquire(&root)?;
        let (saved, _) = observer.request_receipt(instance, &mutation_key)?;
        let saved = saved.expect("accepted mutation lost at shutdown");
        // Distinct keys for the same pending Inspect join its original Job.
        assert_eq!(saved.id, id);
        assert_eq!(
            observer.queued_jobs_observation(project.binding, 2)?.len(),
            1
        );
        assert_eq!(saved.project, project.binding);
        assert_eq!(saved.attempts, 0);

        assert_eq!(pending.load(Ordering::Acquire), 0);
        Ok(())
    }

    #[test]
    fn timed_out_metadata_keeps_ownership_and_exact_key_before_and_after_commit() -> Result<()> {
        use airk_core::service::{JobKind, RequestKey};
        for commit_before_timeout in [false, true] {
            let owner = airk_host::test_support::tempdir()?;
            let root = owner.path().join("runtime");
            crate::local_ipc::prepare_root(&root)?;
            let caller = Incarnation::from_bytes([91; 16]);
            let mut registry = ServiceRegistry::open(&root, caller)?;
            let project = ProjectRegistration::new(
                owner.path().join("source").to_str().unwrap().into(),
                owner.path().join("data").to_str().unwrap().into(),
                "unknown-receipt".into(),
            )?;
            registry.register(&project)?;
            let (namespace, epoch) = registry.request_epoch()?;
            let request = ControlMethod::Enqueue {
                project: project.binding,
                caller,
                key: RequestKey {
                    namespace,
                    epoch,
                    nonce: caller,
                },
                kind: JobKind::Index,
            };
            let (sender, receiver) = mailbox::channel(2);
            let (release, gate) = sync_channel(1);
            let (committed, receipt) = sync_channel(1);
            let pending = Arc::new(AtomicUsize::new(0));
            let active = pending.clone();
            // Gate the actual registry operation or its acknowledgement. This
            // forces both ambiguous outcomes without relying on disk speed.
            let thread = std::thread::spawn(move || {
                for attempt in 0..2 {
                    let Envelope::Request(method, reply, _) =
                        receiver.recv_timeout(Duration::from_secs(15)).unwrap()
                    else {
                        panic!("unexpected native event");
                    };
                    if attempt == 0 && !commit_before_timeout {
                        gate.recv_timeout(Duration::from_secs(15)).unwrap();
                    }
                    let response = execute(&mut registry, *method).unwrap();
                    if attempt == 0 {
                        let ControlResponse::Job { job } = &response else {
                            panic!("missing committed job")
                        };
                        committed.send(job.id).unwrap();
                        if commit_before_timeout {
                            gate.recv_timeout(Duration::from_secs(15)).unwrap();
                        }
                    }
                    active.fetch_sub(1, Ordering::AcqRel);
                    let _ = reply.send(response);
                }
            });
            let management = Management {
                root: PathBuf::new(),
                eyes: Some(look::eyes_here()),
                supervisor_control: None,
                stop_wait_budget: AUTOMATIC_CHECK_STOP_WAIT,
                checkpoint_pause: Arc::new(AtomicBool::new(false)),
                checkpoint_observed: Arc::new(AtomicBool::new(false)),
                sender: Some(Arc::new(sender)),
                thread: Some(thread),
                pending,
                plans: Arc::new(AtomicBool::new(false)),
                unread: Arc::new(AtomicBool::new(false)),
                missing: Arc::new(AtomicUsize::new(0)),
            };
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let unknown = runtime.block_on(management.request(request.clone()));
            assert!(
                matches!(unknown, ControlResponse::Failure { code } if code == "registry_response_unknown_retry_with_key")
            );
            assert!(
                !management.can_idle_exit(),
                "unknown work released ownership"
            );
            let before = receipt.try_recv();
            assert_eq!(before.is_ok(), commit_before_timeout);
            release.send(())?;
            let original = before.or_else(|_| receipt.recv_timeout(Duration::from_secs(15)))?;
            let ControlResponse::Job { job } = runtime.block_on(management.request(request)) else {
                panic!("same-key retry lost its receipt")
            };
            assert_eq!(job.id, original, "same-key retry duplicated native work");
            assert!(management.can_idle_exit());
            assert!(!owner.path().join("source").exists());
            assert!(!owner.path().join("data").exists());
        }
        Ok(())
    }
    #[derive(Clone, Copy)]
    enum DelayedMutation {
        Watch,
        Inspect,
        Configure,
    }

    #[tokio::test(start_paused = true)]
    async fn delayed_watch_reply_settles_through_the_original_project_status() -> Result<()> {
        delayed_mutation_settles(DelayedMutation::Watch).await
    }

    #[tokio::test(start_paused = true)]
    async fn delayed_inspection_reply_recovers_the_original_saved_job() -> Result<()> {
        delayed_mutation_settles(DelayedMutation::Inspect).await
    }

    #[tokio::test(start_paused = true)]
    async fn delayed_configuration_reply_recovers_the_original_saved_job() -> Result<()> {
        delayed_mutation_settles(DelayedMutation::Configure).await
    }

    async fn delayed_mutation_settles(case: DelayedMutation) -> Result<()> {
        use airk_core::{
            identity::Sha256Digest,
            service::{JobKind, RequestKey},
            service_configuration::{ConfigurationRequest, ProjectConfiguration},
        };
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        crate::local_ipc::prepare_root(&root)?;
        let caller = Incarnation::from_bytes([92; 16]);
        let mut registry = ServiceRegistry::open(&root, caller)?;
        let project = ProjectRegistration::new(
            owner.path().join("source").to_str().unwrap().into(),
            owner.path().join("data").to_str().unwrap().into(),
            "delayed-mutation".into(),
        )?;
        registry.register(&project)?;
        registry.configure_watch(project.binding, false)?;
        let (namespace, epoch) = registry.request_epoch()?;
        let key = RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([93; 16]),
        };
        let request = match case {
            DelayedMutation::Watch => ControlMethod::ConfigureWatch {
                project: project.binding,
                enabled: true,
            },
            DelayedMutation::Inspect => ControlMethod::Enqueue {
                project: project.binding,
                caller,
                key,
                kind: JobKind::Inspect,
            },
            DelayedMutation::Configure => ControlMethod::ConfigureProject {
                project: project.binding,
                caller,
                key,
                request: Box::new(ConfigurationRequest {
                    prepare: false,
                    incarnation: caller,
                    settings: Sha256Digest::from_bytes([94; 32]),
                    configuration: ProjectConfiguration::Detail {
                        level: airk_core::extraction::IndexDetail::Balanced,
                    },
                }),
            },
        };
        let recovery = match case {
            DelayedMutation::Watch => ControlMethod::Watch {
                project: project.binding,
            },
            _ => request.clone(),
        };
        let (sender, receiver) = mailbox::channel(2);
        let management = Management {
            root: PathBuf::new(),
            eyes: Some(look::eyes_here()),
            supervisor_control: None,
            stop_wait_budget: AUTOMATIC_CHECK_STOP_WAIT,
            checkpoint_pause: Arc::new(AtomicBool::new(false)),
            checkpoint_observed: Arc::new(AtomicBool::new(false)),
            sender: Some(Arc::new(sender)),
            thread: None,
            pending: Arc::new(AtomicUsize::new(0)),
            plans: Arc::new(AtomicBool::new(false)),
            unread: Arc::new(AtomicBool::new(false)),
            missing: Arc::new(AtomicUsize::new(0)),
        };
        let mut apply = |method| match method {
            ControlMethod::ConfigureProject {
                project,
                caller,
                key,
                request,
            } => {
                // The library test has no installed runtime receipt. Supply a
                // fixed engine identity to the real registry configuration path.
                Ok(ControlResponse::Job {
                    job: registry.enqueue_configuration(
                        project,
                        caller,
                        &key,
                        &request,
                        Sha256Digest::from_bytes([95; 32]),
                    )?,
                })
            }
            method => execute(&mut registry, method),
        };
        // Hold the request in the actor queue and let the paused clock advance
        // to the production response wait. The accepted operation can still commit.
        let response = management.request(request).await;
        assert!(matches!(response, ControlResponse::Failure { code }
            if code == "registry_response_unknown_retry_with_key"));
        assert!(!management.can_idle_exit());
        let Envelope::Request(method, reply, None) = receiver.try_recv()? else {
            panic!("timed-out request disappeared");
        };
        let committed = match reply.send(apply(*method)?) {
            Err(response) => *response,
            Ok(()) => panic!("expired caller received the delayed response"),
        };
        management.pending.fetch_sub(1, Ordering::AcqRel);
        let (observed, settled) = tokio::join!(management.request(recovery), async {
            let Envelope::Request(method, reply, None) = receiver.try_recv()? else {
                anyhow::bail!("recovery request disappeared");
            };
            let response = apply(*method)?;
            management.pending.fetch_sub(1, Ordering::AcqRel);
            assert!(reply.send(response).is_ok());
            Ok::<_, anyhow::Error>(())
        });
        settled?;
        match (case, committed, observed) {
            (
                DelayedMutation::Watch,
                ControlResponse::Watch {
                    observation: first, ..
                },
                ControlResponse::Watch {
                    project: observed,
                    observation,
                },
            ) => {
                assert_eq!(observed, project.binding);
                assert!(observation.enabled);
                assert_eq!(observation.requested_revision, first.requested_revision);
            }
            (
                DelayedMutation::Inspect | DelayedMutation::Configure,
                ControlResponse::Job { job: first },
                ControlResponse::Job { job },
            ) => {
                let expected = if matches!(case, DelayedMutation::Inspect) {
                    JobKind::Inspect
                } else {
                    JobKind::Configure
                };
                assert_eq!(job.kind, expected);
                assert_eq!(job.project, project.binding);
                assert_eq!(job.id, first.id);
            }
            _ => panic!("recovery did not observe the expected state or job"),
        }
        assert!(management.can_idle_exit());
        Ok(())
    }

    #[test]
    fn console_explains_paused_maintenance_owner_without_pausing_the_project() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        crate::local_ipc::prepare_root(&root)?;
        let service = Incarnation::from_bytes([76; 16]);
        let mut registry = ServiceRegistry::open(&root, service)?;
        let project =
            ProjectRegistration::new("/source".into(), "/data".into(), "plan-wait".into())?;
        registry.register(&project)?;
        let (namespace, epoch) = registry.request_epoch()?;
        let plan = registry.create_maintenance_plan(
            service,
            &airk_core::service::RequestKey {
                namespace,
                epoch,
                nonce: service,
            },
            &airk_core::service_maintenance::RepairRequest {
                selection: airk_core::service_maintenance::RepairSelection::Selected(vec![
                    project.binding,
                ]),
                operation: airk_core::service_maintenance::RepairOperation::Verify,
            },
            1000,
            airk_core::identity::Sha256Digest::from_bytes([2; 32]),
        )?;
        registry.advance_maintenance_plans(1100)?;
        registry.pause_maintenance_plan(plan.id, true, 1200)?;
        let page = console_page(&mut registry, None, None, 1, 1300)?;
        let row = &page.projects[0];
        assert!(!row.project.paused);
        assert!(!row.pending_paused);
        let gate = row.pending_gate.as_ref().unwrap();
        assert_eq!(gate.plan, Some(plan.id));
        assert_eq!(gate.code, "maintenance_plan_paused");
        assert_eq!(gate.job, row.pending_job.as_ref().unwrap().id);
        let encoded = serde_json::to_value(&page)?;
        assert_eq!(
            encoded["projects"][0]["pending_gate"]["code"],
            "maintenance_plan_paused"
        );
        assert!(registry.next_pending_job(project.binding)?.is_none());
        Ok(())
    }
    #[test]
    fn console_observes_paused_queue_without_admitting_or_opening_project_state() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        crate::local_ipc::prepare_root(&root)?;
        let service = Incarnation::from_bytes([77; 16]);
        let mut registry = ServiceRegistry::open(&root, service)?;
        let project = ProjectRegistration::new("/source".into(), "/data".into(), "queued".into())?;
        registry.register(&project)?;
        registry.pause(project.binding, true)?;
        let (namespace, epoch) = registry.request_epoch()?;
        let job = registry.enqueue(
            project.binding,
            service,
            &airk_core::service::RequestKey {
                namespace,
                epoch,
                nonce: service,
            },
            airk_core::service::JobKind::Index,
        )?;
        let page = console_page(&mut registry, None, None, 1, 100)?;
        let row = &page.projects[0];
        assert_eq!(row.pending_job.as_ref().unwrap().id, job.id);
        assert!(row.pending_paused);
        assert!(row.progress.is_none());
        assert!(registry.next_pending_job(project.binding)?.is_none());
        assert!(row.failed_observations.is_empty());
        Ok(())
    }
    #[test]
    fn console_pages_bound_complete_rows_and_isolate_damaged_cached_observations() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        crate::local_ipc::prepare_root(&root)?;
        let service = Incarnation::from_bytes([77; 16]);
        let mut registry = ServiceRegistry::open(&root, service)?;
        let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
        let mut bindings = Vec::new();
        for n in 0..32u8 {
            let project = ProjectRegistration::new(
                owner
                    .path()
                    .join("sources")
                    .join("s".repeat(160))
                    .join("r".repeat(180))
                    .join(format!("p-{n}"))
                    .to_str()
                    .unwrap()
                    .into(),
                owner
                    .path()
                    .join("data")
                    .join("d".repeat(160))
                    .join("r".repeat(180))
                    .join(format!("p-{n}"))
                    .to_str()
                    .unwrap()
                    .into(),
                format!("fixture-{n:02}-{}", "x".repeat(100)),
            )?;
            registry.register(&project)?;
            let mut lease = airk_store::service::ProjectLease::acquire(&root, project.binding)?;
            let epoch = registry.admit_worker(&mut lease)?;
            let worker = airk_core::service::WorkerIdentity {
                service,
                worker: Incarnation::from_bytes([n + 1; 16]),
                project: project.binding,
                fencing_generation: epoch,
            };
            let observation = serde_json::json!({"worker":worker,"current_fencing_generation":epoch,"job":project.binding,"observed_unix_ms":1,
                "snapshot":{"schema":"airk.index.inspection/2","project":project.binding,"incarnation":worker.worker,"publication":null,"settings_digest":null,
                "index_state":"unavailable","source_state":"unknown","recovery_required":null,
                "indexed_files":u64::MAX,
                "discovery":{"state":"ready","processed_artifacts":u64::MAX,"committed_artifacts":u64::MAX,"total_artifacts":u64::MAX,"failed":false},
                "failure":"index_observation_failed","storage":{"collection_used_bytes":u64::MAX,"collection_reserved_bytes":u64::MAX,
                    "collection_limit_bytes":u64::MAX,"root_available_bytes":u64::MAX,"physical_available_growth_bytes":u64::MAX,"replacement_estimate_bytes":u64::MAX}}});
            let parsed: airk_core::service_inspection::InspectionObservation =
                serde_json::from_value(observation)?;
            parsed.snapshot.validate()?;
            sql.execute(
                "INSERT INTO service_inspections(project,payload) VALUES(?1,?2)",
                rusqlite::params![project.binding.to_string(), serde_json::to_vec(&parsed)?],
            )?;
            bindings.push(project.binding);
        }
        let mut after = None;
        let mut revision = None;
        let mut seen = std::collections::BTreeSet::new();
        let mut pages = 0;
        loop {
            let page = console_page(&mut registry, after, revision, 32, 100)?;
            pages += 1;
            assert!(page.cached);
            assert_eq!(page.observed_unix_ms, 100);
            assert!(serde_json::to_vec(&page)?.len() <= MAX_PAGE_BYTES);
            for row in &page.projects {
                assert!(seen.insert(row.project.registration.binding));
                assert!(row.inspection.is_some());
            }
            revision = Some(page.revision);
            match page.after {
                Some(next) => {
                    assert!(after.is_none_or(|previous| next > previous));
                    after = Some(next);
                }
                None => break,
            }
            assert!(pages < 32);
        }
        assert_eq!(seen.len(), 32);
        assert!(pages > 1, "fixture must exercise byte-budget continuation");
        sql.execute(
            "UPDATE service_inspections SET payload=?1 WHERE project=?2",
            rusqlite::params![b"{broken".as_slice(), bindings[0].to_string()],
        )?;
        let mut after = None;
        let mut found = false;
        loop {
            let page = console_page(&mut registry, after, revision, 32, 200)?;
            if let Some(row) = page
                .projects
                .iter()
                .find(|row| row.project.registration.binding == bindings[0])
            {
                assert!(row.inspection.is_none());
                assert!(
                    row.failed_observations
                        .iter()
                        .any(|kind| matches!(kind, ObservationKind::Inspection))
                );
                found = true;
            }
            match page.after {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        assert!(found);
        assert!(
            !owner.path().join("sources").exists() && !owner.path().join("data").exists(),
            "console metadata created/opened project namespaces"
        );
        registry.register(&ProjectRegistration::new(
            owner.path().join("fresh-source").to_str().unwrap().into(),
            owner.path().join("fresh-data").to_str().unwrap().into(),
            "fresh".into(),
        )?)?;
        assert!(
            console_page(&mut registry, None, revision, 32, 300).is_err(),
            "changed registry accepted old pagination identity"
        );
        Ok(())
    }

    #[tokio::test]
    async fn folder_change_preempt_waits_for_running_automatic_check_and_reports_timeout_when_stuck()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().canonicalize()?.join("control");
        crate::local_ipc::prepare_root(&root)?;
        let instance = Incarnation::from_bytes([151; 16]);
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
        let project = ProjectRegistration::new(
            owner.path().join("source").to_str().unwrap().into(),
            owner.path().join("data").to_str().unwrap().into(),
            "preempt-mgmt".into(),
        )?;
        let index_id =
            airk_core::index_catalog::IndexId::from_identity(Incarnation::from_bytes([152; 16]));
        let (ns, epoch, job_id) = {
            let mut registry = ServiceRegistry::open(&root, instance)?;
            registry.register(&project)?;
            let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
            sql.execute(
                "INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,'Preempt',1,1,0,NULL,0,'complete')",
                rusqlite::params![
                    index_id.to_string(),
                    project.binding.to_string(),
                    project.root,
                    project.data_root,
                    project.collection
                ],
            )?;
            let intent = serde_json::to_vec(&serde_json::json!({
                "version": 1,
                "head": {
                    "incarnation": Incarnation::from_bytes([153; 16]),
                    "sequence": 0,
                    "digest": airk_core::identity::Sha256Digest::from_bytes([154; 32])
                },
                "allowance": 512u64 << 20
            }))?;
            sql.execute(
                "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
                 VALUES(?1,1,0,NULL,0,0,?2,NULL,NULL,0)",
                rusqlite::params![project.binding.to_string(), intent],
            )?;
            let auto_job = registry.enqueue_automatic_audit(
                project.binding,
                1,
                Incarnation::from_bytes([155; 16]),
                Incarnation::from_bytes([156; 16]),
                0,
            )?;
            let mut worker_lease =
                airk_store::service::ProjectLease::acquire(&root, project.binding)?;
            registry.admit_worker(&mut worker_lease)?;
            registry
                .claim_job_id(&worker_lease, auto_job.id)?
                .expect("running automatic check");
            let (ns, epoch) = registry.saved_request_epoch()?;
            (ns, epoch, auto_job.id)
        };
        let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            root.clone(),
            instance,
            log.clone(),
        )?;
        let management = Management::start_with_catalog(
            root.clone(),
            instance,
            sources.wake_handle(),
            log,
            lease,
            None,
            None,
        )?
        .with_stop_wait_budget(Duration::from_millis(200));

        // 1. Stuck running automatic check -> times out with automatic_check_stop_timed_out = true.
        let key1 = airk_core::service::RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([158; 16]),
        };
        let Err(timeout_err) = management
            .preempt_folder_change_automatic_check(
                index_id,
                Incarnation::from_bytes([159; 16]),
                key1,
                None,
                None,
            )
            .await
        else {
            anyhow::bail!("expected SourceChangeBusy on stop timeout");
        };
        let ControlResponse::SourceChangeBusy { code, busy } = *timeout_err else {
            anyhow::bail!(
                "expected SourceChangeBusy on stop timeout, got {}",
                serde_json::to_value(&*timeout_err)?
            );
        };
        assert_eq!(code, "source_change_jobs_pending");
        assert!(busy.automatic_check_stop_timed_out);
        assert_eq!(busy.jobs.len(), 1);
        assert_eq!(busy.jobs[0].id, job_id);
        assert!(busy.jobs[0].automatic);

        // 2. Yielding automatic check that stops promptly -> preempt succeeds with Ok(Some(project)).
        let root_bg = root.clone();
        let stopper = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if let Ok(saved) = ServiceRegistry::open_saved(&root_bg)
                    && saved.cancellation_requested(job_id).unwrap_or(false)
                {
                    let sql =
                        rusqlite::Connection::open(root_bg.join("service-1.4.sqlite3")).unwrap();
                    let canceled =
                        serde_json::to_vec(&airk_core::service::JobOutcome::Canceled).unwrap();
                    sql.execute(
                        "UPDATE service_jobs SET state='canceled', outcome=?1 WHERE id=?2",
                        rusqlite::params![canceled, job_id.to_string()],
                    )
                    .unwrap();
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("cancellation was never requested for yielding automatic check");
        });
        let management_fast = management.with_stop_wait_budget(Duration::from_secs(3));
        let key2 = airk_core::service::RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([160; 16]),
        };
        let result = management_fast
            .preempt_folder_change_automatic_check(
                index_id,
                Incarnation::from_bytes([159; 16]),
                key2,
                None,
                None,
            )
            .await;
        stopper.join().expect("stopper thread");
        assert_eq!(result.ok(), Some(Some(project.binding)));
        Ok(())
    }

    #[tokio::test]
    async fn unexpected_preempt_error_fails_closed_without_running_apply() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().canonicalize()?.join("control");
        crate::local_ipc::prepare_root(&root)?;
        let instance = Incarnation::from_bytes([161; 16]);
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
        let project = ProjectRegistration::new(
            owner.path().join("source").to_str().unwrap().into(),
            owner.path().join("data").to_str().unwrap().into(),
            "preempt-fail-closed".into(),
        )?;
        let index_id =
            airk_core::index_catalog::IndexId::from_identity(Incarnation::from_bytes([162; 16]));
        let (ns, epoch) = {
            let mut registry = ServiceRegistry::open(&root, instance)?;
            registry.register(&project)?;
            let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
            sql.execute(
                "INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,'Corrupt',1,1,0,NULL,0,'complete')",
                rusqlite::params![
                    index_id.to_string(),
                    project.binding.to_string(),
                    project.root,
                    project.data_root,
                    project.collection
                ],
            )?;
            registry.saved_request_epoch()?
        };
        let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            root.clone(),
            instance,
            log.clone(),
        )?;
        let management = Management::start_with_catalog(
            root.clone(),
            instance,
            sources.wake_handle(),
            log,
            lease,
            None,
            None,
        )?;
        // Corrupt audit intent JSON after startup so Management's open registry
        // hits an unexpected decode error inside preempt_automatic_audit_for_index.
        {
            let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
            sql.execute(
                "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
                 VALUES(?1,1,0,NULL,0,0,?2,NULL,NULL,0)",
                rusqlite::params![project.binding.to_string(), b"{corrupt".as_slice()],
            )?;
        }
        let Err(refused) = management
            .preempt_folder_change_automatic_check(
                index_id,
                Incarnation::from_bytes([163; 16]),
                airk_core::service::RequestKey {
                    namespace: ns,
                    epoch,
                    nonce: Incarnation::from_bytes([164; 16]),
                },
                None,
                None,
            )
            .await
        else {
            anyhow::bail!("unexpected preempt error must fail closed, not return Ok(None)");
        };
        assert_eq!(
            serde_json::to_value(&*refused)?,
            serde_json::json!({"status": "failure", "code": "invalid_registry_request"})
        );
        Ok(())
    }

    #[tokio::test]
    async fn stale_folder_change_refuses_before_canceling_running_automatic_check() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let base = owner.path().canonicalize()?;
        let root = base.join("control");
        let instance = Incarnation::from_bytes([171; 16]);
        drop(airk_host::catalog_test_fixture::authority_one(
            &root, instance,
        )?);
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
        let mut registry = ServiceRegistry::open_for_service(&lease, instance)?;
        registry.record_service_instance(&lease, instance)?;
        let data = base.join("folder-71-data");
        std::fs::create_dir(&data)?;
        airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
        let folder = airk_host::catalog_test_fixture::empty_folder(&mut registry, &base, 71)?;
        let index_id = folder.index_id;
        // Bump catalog revision so we have a valid stale revision >= 1.
        let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
        let binding_str: String = sql.query_row(
            "SELECT active_registration FROM index_definitions WHERE id=?1",
            [index_id.to_string()],
            |row| row.get(0),
        )?;
        let binding: ProjectBinding = binding_str.parse()?;
        sql.execute(
            "UPDATE index_catalog_meta SET revision=revision+1 WHERE id=1",
            [],
        )?;
        let intent = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "head": {
                "incarnation": Incarnation::from_bytes([174; 16]),
                "sequence": 0,
                "digest": airk_core::identity::Sha256Digest::from_bytes([175; 32])
            },
            "allowance": 512u64 << 20
        }))?;
        sql.execute(
            "DELETE FROM service_jobs WHERE project=?1",
            [binding.to_string()],
        )?;
        sql.execute(
            "DELETE FROM service_background WHERE project=?1",
            [binding.to_string()],
        )?;
        sql.execute(
            "DELETE FROM service_background_audit WHERE project=?1",
            [binding.to_string()],
        )?;
        sql.execute(
            "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
             VALUES(?1,1,0,NULL,0,0,?2,NULL,NULL,0)",
            rusqlite::params![binding.to_string(), intent],
        )?;
        let auto_job = registry.enqueue_automatic_audit(
            binding,
            1,
            Incarnation::from_bytes([176; 16]),
            Incarnation::from_bytes([177; 16]),
            0,
        )?;
        let mut worker_lease = airk_store::service::ProjectLease::acquire(&root, binding)?;
        registry.admit_worker(&mut worker_lease)?;
        registry
            .claim_job_id(&worker_lease, auto_job.id)?
            .expect("running automatic check");
        let (ns, epoch) = registry.saved_request_epoch()?;
        let catalog = registry.catalog_state()?.context("active catalog")?;
        let current_rev = catalog.revision;
        drop(worker_lease);
        drop(registry);
        let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            root.clone(),
            instance,
            log.clone(),
        )?;
        let management = Management::start_with_catalog(
            root.clone(),
            instance,
            sources.wake_handle(),
            log,
            lease,
            None,
            None,
        )?
        .with_stop_wait_budget(Duration::from_millis(100));
        let job_id = auto_job.id;
        let original_intent = intent;
        let stale_rev = airk_core::index_catalog::CatalogRevision::try_from(current_rev.get() - 1)?;
        let request = airk_core::catalog_management::CatalogRequest {
            caller: Incarnation::from_bytes([178; 16]),
            key: airk_core::service::RequestKey {
                namespace: ns,
                epoch,
                nonce: Incarnation::from_bytes([179; 16]),
            },
            expected_catalog_revision: stale_rev,
            operation: airk_core::catalog_management::CatalogOperation::ChangeIndexPolicy {
                id: index_id,
                expected_source_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
                expected_policy_epoch: 0,
                expected_policy_digest: None,
                change: airk_core::source_policy::PolicyChange::Trim {
                    rule_id: airk_core::index_catalog::DenyId::from_identity(
                        Incarnation::from_bytes([180; 16]),
                    ),
                    selector: airk_core::index_catalog::ScopeAtom {
                        source_root_id: airk_core::index_catalog::SourceRootId::from_identity(
                            Incarnation::from_bytes([181; 16]),
                        ),
                        kind: airk_core::index_catalog::PathScope::Subtree,
                        path: "private".into(),
                    },
                },
                configuration: Box::new(airk_core::service_configuration::ConfigurationRequest {
                    incarnation: Incarnation::from_bytes([182; 16]),
                    settings: airk_core::identity::Sha256Digest::from_bytes([183; 32]),
                    prepare: false,
                    configuration:
                        airk_core::service_configuration::ProjectConfiguration::Unregister,
                }),
                engine_identity: airk_core::identity::Sha256Digest::from_bytes([184; 32]),
            },
        };
        let response = management
            .request(ControlMethod::CatalogApply {
                request,
                preview_digest: airk_core::identity::Sha256Digest::from_bytes([185; 32]),
            })
            .await;
        assert!(
            matches!(&response, ControlResponse::Failure { code } if code == "catalog_revision_changed"),
            "stale folder change must refuse with catalog_revision_changed, got {}",
            serde_json::to_value(&response)?
        );
        // Running automatic check must NOT have been canceled or suspended.
        let saved = ServiceRegistry::open_saved(&root)?;
        assert!(
            !saved.cancellation_requested(job_id)?,
            "stale folder change must NOT request cancellation of running automatic check"
        );
        let after_intent: Vec<u8> = sql.query_row(
            "SELECT intent FROM service_background_audit WHERE project=?1",
            [binding.to_string()],
            |row| row.get(0),
        )?;
        assert_eq!(
            after_intent, original_intent,
            "stale folder change must leave automatic audit intent untouched"
        );
        Ok(())
    }

    #[tokio::test]
    async fn cancel_and_cancel_pending_refuse_exclusion_job_until_ended() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().canonicalize()?.join("control");
        crate::local_ipc::prepare_root(&root)?;
        let instance = Incarnation::from_bytes([191; 16]);
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
        let project = ProjectRegistration::new(
            owner.path().join("source").to_str().unwrap().into(),
            owner.path().join("data").to_str().unwrap().into(),
            "cancel-excl".into(),
        )?;
        let index_id =
            airk_core::index_catalog::IndexId::from_identity(Incarnation::from_bytes([192; 16]));
        let (excl_job_id, other_cfg_job_id) = {
            let mut registry = ServiceRegistry::open(&root, instance)?;
            registry.register(&project)?;
            let (ns, epoch) = registry.saved_request_epoch()?;
            let policy = airk_core::source_policy::SourcePolicy {
                schema: airk_core::source_policy::POLICY_SCHEMA.into(),
                index_id,
                owner_binding: project.binding,
                namespace: "collections-1.4".into(),
                collection: project.collection.clone(),
                epoch: airk_core::index_catalog::CatalogRevision::INITIAL,
                roots: vec![airk_core::source_policy::SourceRoot {
                    id: airk_core::index_catalog::SourceRootId::from_identity(
                        Incarnation::from_bytes([193; 16]),
                    ),
                    canonical_path: project.root.clone(),
                    aliases: Vec::new(),
                    owner: true,
                }],
                positive_includes: None,
                denies: Vec::new(),
                generated_files: None,
            };
            let excl_req = airk_core::service_configuration::ConfigurationRequest {
                incarnation: Incarnation::from_bytes([194; 16]),
                settings: airk_core::identity::Sha256Digest::from_bytes([195; 32]),
                prepare: false,
                configuration:
                    airk_core::service_configuration::ProjectConfiguration::ApplySourcePolicy {
                        policy: Box::new(policy),
                        operation_id: Incarnation::from_bytes([196; 16]),
                    },
            };
            let excl_job_id = airk_core::identity::Sha256Digest::from_bytes([197; 32]);
            let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
            sql.execute(
                "INSERT INTO service_jobs(id,project,kind,state,attempts,epoch,outcome) VALUES(?1,?2,'configure','pending',0,0,NULL)",
                rusqlite::params![excl_job_id.to_string(), project.binding.to_string()],
            )?;
            let work = airk_core::service_configuration::ConfigurationWork {
                request: excl_req,
                engine: airk_core::identity::Sha256Digest::from_bytes([198; 32]),
            };
            sql.execute(
                "INSERT INTO service_configuration(job,payload,result) VALUES(?1,?2,zeroblob(16392))",
                rusqlite::params![excl_job_id.to_string(), serde_json::to_vec(&work)?],
            )?;
            let other = registry.enqueue_configuration(
                project.binding,
                Incarnation::from_bytes([199; 16]),
                &airk_core::service::RequestKey {
                    namespace: ns,
                    epoch,
                    nonce: Incarnation::from_bytes([200; 16]),
                },
                &airk_core::service_configuration::ConfigurationRequest {
                    incarnation: Incarnation::from_bytes([201; 16]),
                    settings: airk_core::identity::Sha256Digest::from_bytes([202; 32]),
                    prepare: false,
                    configuration:
                        airk_core::service_configuration::ProjectConfiguration::Unregister,
                },
                airk_core::identity::Sha256Digest::from_bytes([203; 32]),
            )?;
            (excl_job_id, other.id)
        };
        let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            root.clone(),
            instance,
            log.clone(),
        )?;
        let management = Management::start_with_catalog(
            root.clone(),
            instance,
            sources.wake_handle(),
            log,
            lease,
            None,
            None,
        )?;

        // 1. Waiting ApplySourcePolicy job refused by BOTH Cancel and CancelPending.
        for method in [
            ControlMethod::Cancel { id: excl_job_id },
            ControlMethod::CancelPending { id: excl_job_id },
        ] {
            let response = management.request(method).await;
            assert!(
                matches!(&response, ControlResponse::Failure { code } if code == "exclusion_job_not_cancelable"),
                "waiting exclusion job must refuse with exclusion_job_not_cancelable, got {}",
                serde_json::to_value(&response)?
            );
        }
        assert_eq!(
            ServiceRegistry::open_saved(&root)?.job(excl_job_id)?.state,
            airk_core::service::JobState::Pending
        );

        // 2. Running ApplySourcePolicy job refused by Cancel and CancelPending with no cancellation row.
        {
            let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
            sql.execute(
                "UPDATE service_jobs SET state='running' WHERE id=?1",
                [excl_job_id.to_string()],
            )?;
        }
        for method in [
            ControlMethod::Cancel { id: excl_job_id },
            ControlMethod::CancelPending { id: excl_job_id },
        ] {
            let response = management.request(method).await;
            assert!(
                matches!(&response, ControlResponse::Failure { code } if code == "exclusion_job_not_cancelable"),
                "running exclusion job must refuse with exclusion_job_not_cancelable, got {}",
                serde_json::to_value(&response)?
            );
        }
        assert!(
            !ServiceRegistry::open_saved(&root)?.cancellation_requested(excl_job_id)?,
            "refused cancel must not write service_job_cancellation"
        );

        // 3. Other Configure job keeps its present cancelable behavior.
        let other_resp = management
            .request(ControlMethod::CancelPending {
                id: other_cfg_job_id,
            })
            .await;
        assert!(
            matches!(&other_resp, ControlResponse::Job { job } if job.state == airk_core::service::JobState::Canceled),
            "other Configure job must remain cancelable, got {}",
            serde_json::to_value(&other_resp)?
        );

        // 4. Ended ApplySourcePolicy job keeps its present answer (not refused).
        {
            let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
            let failed = serde_json::to_vec(&airk_core::service::JobOutcome::Failed {
                code: "configuration_outcome_unknown_reinspect".into(),
            })?;
            sql.execute(
                "UPDATE service_jobs SET state='failed', outcome=?1 WHERE id=?2",
                rusqlite::params![failed, excl_job_id.to_string()],
            )?;
        }
        let ended_resp = management
            .request(ControlMethod::Cancel { id: excl_job_id })
            .await;
        assert!(
            matches!(&ended_resp, ControlResponse::Job { job } if job.state == airk_core::service::JobState::Failed),
            "already-ended exclusion job must keep its present answer, got {}",
            serde_json::to_value(&ended_resp)?
        );
        Ok(())
    }

    #[tokio::test]
    async fn stop_wait_bounds_registry_reads_uses_last_seen_job_and_settled_allows_apply()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().canonicalize()?.join("control");
        crate::local_ipc::prepare_root(&root)?;
        let instance = Incarnation::from_bytes([211; 16]);
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
        let project = ProjectRegistration::new(
            owner.path().join("source").to_str().unwrap().into(),
            owner.path().join("data").to_str().unwrap().into(),
            "a3-bound".into(),
        )?;
        let index_id =
            airk_core::index_catalog::IndexId::from_identity(Incarnation::from_bytes([212; 16]));
        let (ns, epoch, job_id) = {
            let mut registry = ServiceRegistry::open(&root, instance)?;
            registry.register(&project)?;
            let sql = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
            sql.execute(
                "INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,'A3',1,1,0,NULL,0,'complete')",
                rusqlite::params![
                    index_id.to_string(),
                    project.binding.to_string(),
                    project.root,
                    project.data_root,
                    project.collection
                ],
            )?;
            let intent = serde_json::to_vec(&serde_json::json!({
                "version": 1,
                "head": {
                    "incarnation": Incarnation::from_bytes([213; 16]),
                    "sequence": 0,
                    "digest": airk_core::identity::Sha256Digest::from_bytes([214; 32])
                },
                "allowance": 512u64 << 20
            }))?;
            sql.execute(
                "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
                 VALUES(?1,1,0,NULL,0,0,?2,NULL,NULL,0)",
                rusqlite::params![project.binding.to_string(), intent],
            )?;
            let auto_job = registry.enqueue_automatic_audit(
                project.binding,
                1,
                Incarnation::from_bytes([215; 16]),
                Incarnation::from_bytes([216; 16]),
                0,
            )?;
            let mut worker_lease =
                airk_store::service::ProjectLease::acquire(&root, project.binding)?;
            registry.admit_worker(&mut worker_lease)?;
            registry
                .claim_job_id(&worker_lease, auto_job.id)?
                .expect("running automatic check");
            let (ns, epoch) = registry.saved_request_epoch()?;
            (ns, epoch, auto_job.id)
        };
        let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            root.clone(),
            instance,
            log.clone(),
        )?;
        let management = Management::start_with_catalog(
            root.clone(),
            instance,
            sources.wake_handle(),
            log,
            lease,
            None,
            None,
        )?
        .with_stop_wait_budget(Duration::from_millis(150));

        // Synchronize entry into the stop-wait poll: acquire the exclusive SQLite
        // lock deterministically right before the first poll runs so this test
        // proves the poll itself blocked on SQLite and stayed bounded by the budget.
        let lock_root = root.clone();
        let (enter_poll_tx, enter_poll_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (locked_tx, locked_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let locked_rx = std::sync::Mutex::new(locked_rx);
        *BEFORE_STOP_WAIT_POLL_HOOK
            .lock()
            .expect("stop-wait hook lock") = Some(Box::new(move || {
            enter_poll_tx
                .send(())
                .expect("signal locker to acquire lock");
            locked_rx
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .expect("locker must hold exclusive SQLite lock before poll starts");
        }));
        let locker = std::thread::spawn(move || {
            enter_poll_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("preempt must reach stop-wait poll");
            let saved = ServiceRegistry::open_saved(&lock_root).expect("saved registry");
            assert!(
                saved.cancellation_requested(job_id).unwrap_or(false),
                "cancellation must already be persisted before stop-wait poll"
            );
            drop(saved);
            let mut conn =
                rusqlite::Connection::open(lock_root.join("service-1.4.sqlite3")).unwrap();
            let tx = conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)
                .unwrap();
            locked_tx
                .send(())
                .expect("signal poll to proceed under lock");
            std::thread::sleep(Duration::from_millis(1_500));
            drop(tx);
        });

        let (saw_busy_tx, saw_busy_rx) = std::sync::mpsc::sync_channel::<String>(4);
        *STOP_WAIT_POLL_RESULT_HOOK
            .lock()
            .expect("stop-wait result hook lock") = Some(Box::new(move |res| {
            if let Err(err) = res
                && err.chain().any(|cause| {
                    matches!(
                        cause.downcast_ref::<rusqlite::Error>(),
                        Some(rusqlite::Error::SqliteFailure(code, _))
                            if matches!(
                                code.code,
                                rusqlite::ErrorCode::DatabaseBusy
                                    | rusqlite::ErrorCode::DatabaseLocked
                            )
                    )
                })
            {
                let _ = saw_busy_tx.try_send(format!("{err:#}"));
            }
        }));
        struct ClearResultHook;
        impl Drop for ClearResultHook {
            fn drop(&mut self) {
                *STOP_WAIT_POLL_RESULT_HOOK
                    .lock()
                    .expect("stop-wait result hook lock") = None;
            }
        }
        let _clear_result_hook = ClearResultHook;

        let started = Instant::now();
        let result = management
            .preempt_folder_change_automatic_check(
                index_id,
                Incarnation::from_bytes([217; 16]),
                airk_core::service::RequestKey {
                    namespace: ns,
                    epoch,
                    nonce: Incarnation::from_bytes([218; 16]),
                },
                None,
                None,
            )
            .await;
        let elapsed = started.elapsed();
        let busy_error = saw_busy_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("A3: bounded poll must actually enter with_saved_before and hit the exclusive SQLite lock");
        assert!(
            !busy_error.is_empty(),
            "expected SQLite busy error from bounded read"
        );
        locker.join().expect("locker thread");

        let Err(err) = result else {
            anyhow::bail!("expected bounded stop timeout refusal");
        };
        let ControlResponse::SourceChangeBusy { busy, .. } = *err else {
            anyhow::bail!(
                "expected SourceChangeBusy, got {}",
                serde_json::to_value(&*err)?
            );
        };
        assert!(busy.automatic_check_stop_timed_out);
        assert_eq!(busy.jobs.len(), 1);
        assert_eq!(busy.jobs[0].id, job_id);
        assert!(
            elapsed < Duration::from_millis(900),
            "stop wait and timeout reporting must be bounded by remaining budget (took {elapsed:?}, lock held 1.5s)"
        );
        Ok(())
    }
}

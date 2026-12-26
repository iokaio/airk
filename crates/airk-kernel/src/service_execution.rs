// SPDX-License-Identifier: Apache-2.0
//! Worker-bound service admission. Unscoped work cannot fall back to legacy root slots.
//!
//! A child-process worker installs its one owner for the process (`install`).
//! An in-process worker installs its owner into its own [`ExecutionScope`] and
//! binds that scope on every thread it runs; a bound thread only ever observes
//! its scope's owner, never the process owner or another worker's owner.
use airk_core::{
    execution::{ExecutionMode, ExecutionPlan},
    service::WorkerIdentity,
    service_resources::WorkAllowance,
};
use anyhow::{Context, Result, ensure};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
mod progress;
#[cfg(test)]
mod tests;
struct Owner {
    root: PathBuf,
    identity: WorkerIdentity,
    started: Instant,
    renewed: AtomicU64,
    active: Mutex<Option<airk_core::identity::Incarnation>>,
    paused: AtomicBool,
    canceled: AtomicBool,
    progress: Mutex<Option<progress::Tracker>>,
    stalled: AtomicBool,
    waiting: Mutex<Option<airk_core::service_resources::WaitReason>>,
}
static OWNER: OnceLock<Owner> = OnceLock::new();

/// Why an in-process owner stopped accepting work without reaching a safe
/// point. A child process exits instead; an in-process owner is quarantined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StuckReason {
    /// Accepted work stopped advancing and did not drain after cancellation.
    WorkStalled,
    /// A read passed its hard deadline; its native call may still be running.
    QueryDeadline,
}
impl StuckReason {
    /// The diagnostic code recorded for an owner quarantined for this reason.
    pub fn code(self) -> &'static str {
        match self {
            Self::WorkStalled => "owner_quarantined_work_stalled",
            Self::QueryDeadline => "owner_quarantined_query_deadline",
        }
    }
    fn encode(self) -> u8 {
        match self {
            Self::WorkStalled => 1,
            Self::QueryDeadline => 2,
        }
    }
    fn decode(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::WorkStalled),
            2 => Some(Self::QueryDeadline),
            _ => None,
        }
    }
}

/// One in-process worker's slots. The stop flags exist before its owner is
/// installed, so a stop requested during startup or activation is observed.
#[derive(Default)]
struct ScopeState {
    owner: OnceLock<Owner>,
    /// Set only for a stopped or quarantined owner; never by a work grant.
    draining: AtomicBool,
    /// The first [`StuckReason`], encoded; zero while the owner is healthy.
    stuck: AtomicU8,
}

/// The owner slot of one in-process worker, shared by every thread it binds.
#[derive(Clone, Default)]
pub struct ExecutionScope(Arc<ScopeState>);
thread_local! { static SCOPE: RefCell<Option<ExecutionScope>> = const { RefCell::new(None) }; }

/// Restores the thread's previous binding when dropped.
pub struct ScopeBinding(Option<ExecutionScope>);
impl Drop for ScopeBinding {
    fn drop(&mut self) {
        let previous = self.0.take();
        // A thread-exit binding may drop after this thread's slot is gone.
        let _ = SCOPE.try_with(|slot| *slot.borrow_mut() = previous);
    }
}

impl ExecutionScope {
    pub fn new() -> Self {
        Self::default()
    }
    /// The in-process equivalent of [`install`]: exactly once per scope.
    pub fn install(&self, root: &Path, identity: WorkerIdentity) -> Result<()> {
        ensure!(
            self.0.owner.set(Owner::new(root, identity)?).is_ok(),
            "service execution already installed"
        );
        Ok(())
    }
    /// Bind this scope to the calling thread until the returned guard drops.
    pub fn bind_thread(&self) -> ScopeBinding {
        ScopeBinding(SCOPE.with(|slot| slot.borrow_mut().replace(self.clone())))
    }
    /// The calling thread's binding, for helper threads of the same work.
    /// `None` means the thread uses the process owner, if one is installed.
    pub fn current() -> Option<Self> {
        SCOPE.with(|slot| slot.borrow().clone())
    }
    /// Ask this owner to stop at its next safe point: inside accepted work, and
    /// equally during startup, activation and reads, before or after `install`.
    /// This is the in-process replacement for killing a stopped owner's
    /// process; it is permanent for the scope and never settles the work.
    pub fn drain(&self) {
        self.0.draining.store(true, Ordering::Release);
    }
    pub fn draining(&self) -> bool {
        self.0.draining.load(Ordering::Acquire)
    }
    /// The owner cannot reach a safe point. It accepts no more work, every
    /// later safe point drains, and its supervisor quarantines it: the stuck
    /// thread keeps its lease until it returns. The first reason is kept.
    pub fn quarantine(&self, reason: StuckReason) {
        let _ =
            self.0
                .stuck
                .compare_exchange(0, reason.encode(), Ordering::AcqRel, Ordering::Acquire);
        self.drain();
    }
    pub fn stuck(&self) -> Option<StuckReason> {
        StuckReason::decode(self.0.stuck.load(Ordering::Acquire))
    }
    #[cfg(test)]
    pub(crate) fn mark_stalled_for_test(&self) {
        if let Some(owner) = self.0.owner.get() {
            owner.stalled.store(true, Ordering::Release);
        }
    }
}

fn grant_ttl_ms() -> Option<u64> {
    WORK.with(|slot| slot.borrow().as_ref().map(|work| work.grant.ttl_ms))
}

/// The calling thread's owner: its bound scope's, otherwise the process owner.
fn with_owner<R>(action: impl FnOnce(&Owner) -> R) -> Option<R> {
    SCOPE.with(|slot| match slot.borrow().as_ref() {
        Some(scope) => scope.0.owner.get().map(action),
        None => OWNER.get().map(action),
    })
}
/// The calling thread's in-process owner was asked to drain. A thread that
/// is not bound to a scope (a child process) is never drained this way.
fn bound_scope_draining() -> bool {
    SCOPE.with(|slot| slot.borrow().as_ref().is_some_and(ExecutionScope::draining))
}
fn observe(action: impl FnOnce(&mut progress::Tracker, Instant)) {
    with_owner(|owner| {
        if let Ok(mut progress) = owner.progress.lock()
            && let Some(progress) = progress.as_mut()
        {
            action(progress, Instant::now());
        }
    });
}
pub fn progress() -> Option<airk_core::service_progress::WorkProgress> {
    with_owner(|owner| {
        owner
            .progress
            .lock()
            .ok()?
            .as_ref()
            .map(|tracker| tracker.snapshot(Instant::now()))
    })
    .flatten()
}
pub fn progress_phase(phase: airk_core::service_progress::WorkPhase) {
    progress_waiting(None);
    observe(|progress, now| progress.phase(phase, now));
}
pub fn progress_activity(activity: Option<airk_core::service_progress::WorkActivity>) {
    observe(|progress, _| progress.activity(activity));
}
pub(crate) fn progress_discovered(count: u64) {
    observe(|progress, now| progress.discovered(count, now));
}
pub(crate) fn progress_went_on() {
    observe(|progress, now| progress.went_on(now));
}
pub(crate) fn progress_total_files(total: Option<u64>) {
    observe(|progress, _| progress.total_files(total));
}
/// Metadata only: a wait observation must never reset work advancement clocks.
pub fn progress_waiting(reason: Option<airk_core::service_resources::WaitReason>) {
    observe(|progress, now| progress.wait(reason.is_some(), now));
    with_owner(|owner| {
        if let Ok(mut waiting) = owner.waiting.lock() {
            *waiting = reason;
        }
    });
}
pub fn waiting_for() -> Option<airk_core::service_resources::WaitReason> {
    with_owner(|owner| *owner.waiting.lock().ok()?).flatten()
}
pub fn with_database_admission<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    airk_store::current::with_work_admission(
        Duration::from_secs(30),
        checkpoint,
        |waiting| {
            progress_waiting(
                waiting.then_some(airk_core::service_resources::WaitReason::Publication),
            )
        },
        work,
    )
}
pub(crate) fn progress_capture() {
    observe(|progress, now| progress.capture(now));
}
pub(crate) fn progress_extracted() {
    observe(|progress, now| progress.extracted(now));
}
pub(crate) fn progress_prepared(changes: u64) {
    observe(|progress, now| progress.prepared(changes, now));
}
pub(crate) fn progress_committed(changes: u64) {
    observe(|progress, now| progress.committed(changes, now));
}
pub fn progress_verified(objects: u64) {
    observe(|progress, now| progress.verified(objects, now));
}
pub(crate) fn progress_indexed(event: &airk_core::readiness::IndexProgress) {
    observe(|progress, now| progress.indexed(event, now));
}
struct Work {
    grant: WorkAllowance,
    started: Instant,
    bytes: u64,
}
thread_local! { static WORK: RefCell<Option<Work>> = const { RefCell::new(None) }; }
impl Owner {
    fn new(root: &Path, identity: WorkerIdentity) -> Result<Self> {
        Ok(Owner {
            root: root.canonicalize()?,
            identity,
            started: Instant::now(),
            renewed: AtomicU64::new(0),
            active: Mutex::new(None),
            paused: AtomicBool::new(false),
            canceled: AtomicBool::new(false),
            progress: Mutex::new(None),
            stalled: AtomicBool::new(false),
            waiting: Mutex::new(None),
        })
    }
}
pub fn install(root: &Path, identity: WorkerIdentity) -> Result<()> {
    let owner = Owner::new(root, identity)?;
    ensure!(
        OWNER.set(owner).is_ok(),
        "service execution already installed"
    );
    Ok(())
}
pub fn activate(grant: &WorkAllowance) -> Result<()> {
    grant.validate()?;
    with_owner(|owner| -> Result<()> {
        ensure!(owner.identity == grant.identity, "foreign work grant");
        let mut active = owner
            .active
            .lock()
            .map_err(|_| anyhow::anyhow!("work control unavailable"))?;
        *active = Some(grant.id);
        owner.paused.store(false, Ordering::Release);
        owner.canceled.store(false, Ordering::Release);
        owner.stalled.store(false, Ordering::Release);
        *owner
            .waiting
            .lock()
            .map_err(|_| anyhow::anyhow!("work wait observation unavailable"))? = None;
        *owner
            .progress
            .lock()
            .map_err(|_| anyhow::anyhow!("work observation unavailable"))? =
            Some(progress::Tracker::new(grant, Instant::now()));
        Ok(())
    })
    .context("service execution not installed")??;
    renew(grant.identity)
}
pub fn renew(identity: WorkerIdentity) -> Result<()> {
    with_owner(|owner| -> Result<()> {
        ensure!(owner.identity == identity, "foreign work renewal");
        owner.renewed.store(
            owner.started.elapsed().as_millis().min(u64::MAX as u128) as u64,
            Ordering::Release,
        );
        Ok(())
    })
    .context("service execution not installed")?
}
pub fn control(
    identity: WorkerIdentity,
    id: airk_core::identity::Incarnation,
    paused: bool,
    canceled: bool,
) -> Result<()> {
    with_owner(|owner| -> Result<()> {
        let active = owner
            .active
            .lock()
            .map_err(|_| anyhow::anyhow!("work control unavailable"))?;
        ensure!(
            owner.identity == identity && *active == Some(id),
            "foreign work control"
        );
        owner.paused.store(paused, Ordering::Release);
        observe(|progress, now| progress.pause(paused, now));
        // Cancel is monotonic for a grant; a later pulse cannot revoke it.
        if canceled {
            owner.canceled.store(true, Ordering::Release);
        }
        Ok(())
    })
    .context("service execution not installed")?
}

#[derive(Debug)]
pub struct Canceled;
impl std::fmt::Display for Canceled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("service job canceled at a safe boundary")
    }
}
impl std::error::Error for Canceled {}
#[derive(Debug)]
pub struct WorkStalled;
impl std::fmt::Display for WorkStalled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("service job stopped advancing")
    }
}
impl std::error::Error for WorkStalled {}
/// A stopped in-process owner reached a safe point; its work is not settled.
#[derive(Debug)]
pub struct Draining;
impl std::fmt::Display for Draining {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("service owner stopped at a safe boundary")
    }
}
impl std::error::Error for Draining {}
/// True means the owned worker must exit after safe cancellation failed to drain.
pub fn watchdog() -> bool {
    with_owner(|owner| {
        let mut force = false;
        if let Ok(mut progress) = owner.progress.lock()
            && let Some(progress) = progress.as_mut()
        {
            let (stalled, expired) = progress.watchdog(Instant::now());
            force = expired;
            if stalled {
                owner.stalled.store(true, Ordering::Release);
            }
        }
        force
    })
    .unwrap_or(false)
}
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub(crate) fn refresh_test_rendezvous(point: u8) {
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, SocketAddrV4, TcpStream},
        time::Duration,
    };

    let Some(port) = std::env::var("AIRK_TEST_REFRESH_RENDEZVOUS_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
    else {
        return;
    };
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let limit = Duration::from_secs(20);
    if let Ok(mut stream) = TcpStream::connect_timeout(&address.into(), limit)
        && stream.set_read_timeout(Some(limit)).is_ok()
        && stream.set_write_timeout(Some(limit)).is_ok()
        && stream.write_all(&[point]).is_ok()
    {
        let _ = stream.read_exact(&mut [0]);
    }
}

pub fn checkpoint() -> Result<()> {
    // A drained in-process owner stops at every safe point: inside a work
    // grant, and equally in its startup, activation and reads, which run
    // without one (and possibly before its owner is installed).
    ensure!(!bound_scope_draining(), Draining);
    with_owner(|owner| {
        let Some(ttl) = grant_ttl_ms() else {
            return Ok(());
        };
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        let mut reported_pause = false;
        loop {
            ensure!(!bound_scope_draining(), Draining);
            ensure!(!owner.canceled.load(Ordering::Acquire), Canceled);
            ensure!(!owner.stalled.load(Ordering::Acquire), WorkStalled);
            let elapsed = owner.started.elapsed().as_millis().min(u64::MAX as u128) as u64;
            ensure!(
                elapsed.saturating_sub(owner.renewed.load(Ordering::Acquire)) < ttl,
                "service work allowance expired"
            );
            if !owner.paused.load(Ordering::Acquire) {
                return Ok(());
            }
            #[cfg(all(windows, debug_assertions, feature = "test-support"))]
            if !reported_pause {
                refresh_test_rendezvous(b'p');
                reported_pause = true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    })
    .unwrap_or(Ok(()))
}
/// Non-blocking check for whether the active execution has been told to stop
/// (draining, canceled, stalled, or allowance expired). Never sleeps on pause,
/// so it is safe to call from an in-flight SQLite progress handler.
pub fn stop_requested() -> bool {
    if bound_scope_draining() {
        return true;
    }
    with_owner(|owner| {
        let Some(ttl) = grant_ttl_ms() else {
            return false;
        };
        if owner.canceled.load(Ordering::Acquire) || owner.stalled.load(Ordering::Acquire) {
            return true;
        }
        let elapsed = owner.started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        elapsed.saturating_sub(owner.renewed.load(Ordering::Acquire)) >= ttl
    })
    .unwrap_or(false)
}
pub(crate) fn installed() -> bool {
    with_owner(|_| ()).is_some()
}
pub fn run<T>(grant: WorkAllowance, work: impl FnOnce() -> Result<T>) -> Result<T> {
    grant.validate()?;
    ensure!(
        with_owner(|owner| owner.identity == grant.identity).unwrap_or(false),
        "foreign service work allowance"
    );
    WORK.with(|slot| {
        ensure!(slot.borrow().is_none(), "nested service work grant");
        *slot.borrow_mut() = Some(Work {
            grant,
            started: Instant::now(),
            bytes: 0,
        });
        Ok::<_, anyhow::Error>(())
    })?;
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WORK.with(|slot| *slot.borrow_mut() = None);
        }
    }
    let _reset = Reset;
    airk_store::quota::with_lock_admission(
        Duration::from_secs(30),
        checkpoint,
        |waiting| {
            progress_waiting(
                waiting.then_some(airk_core::service_resources::WaitReason::NativeLock),
            )
        },
        || with_database_admission(work),
    )
}
pub(crate) fn plan(root: &Path) -> Result<Option<ExecutionPlan>> {
    checkpoint()?;
    let Some(owner_root) = with_owner(|owner| owner.root.clone()) else {
        return Ok(None);
    };
    ensure!(
        root.canonicalize()? == owner_root,
        "service grant storage root mismatch"
    );
    WORK.with(|slot| {
        let slot = slot.borrow();
        let work = slot.as_ref().context(crate::execution::CapacityBusy)?;

        Ok(Some(make_plan(&work.grant)))
    })
}
fn make_plan(grant: &WorkAllowance) -> ExecutionPlan {
    ExecutionPlan {
        schema: airk_core::execution::ExecutionPlanSchema::V2,
        mode: ExecutionMode::Automatic,
        logical_cpus: std::thread::available_parallelism().map_or(1, usize::from),
        detected_memory_bytes: crate::limits::machine::memory_bytes(),
        requested_extraction_workers: grant.extraction_threads as usize,
        extraction_workers: grant.extraction_threads as usize,
        working_memory_bytes: grant.working_memory_bytes as usize,
        resource_slots: 0,
        coordination: "service-wide finite work grant; retained until completion or confirmed exit"
            .into(),
    }
}
/// Pace source bytes between bounded artifacts, never inside an atomic publication.
pub(crate) fn source_bytes(bytes: u64) -> Result<()> {
    checkpoint()?;
    let due = WORK.with(|slot| {
        let mut slot = slot.borrow_mut();
        let work = slot.as_mut()?;
        work.bytes = work.bytes.saturating_add(bytes);
        Some((
            work.started,
            Duration::from_secs_f64(
                work.bytes as f64 / work.grant.background_io_bytes_per_second as f64,
            ),
        ))
    });
    if let Some((started, due)) = due {
        while let Some(delay) = due.checked_sub(started.elapsed()) {
            checkpoint()?;
            std::thread::sleep(delay.min(Duration::from_millis(100)));
        }
    }
    Ok(())
}

pub(crate) fn status(root: &Path) -> Result<Option<ExecutionPlan>> {
    let Some(owner_root) = with_owner(|owner| owner.root.clone()) else {
        return Ok(None);
    };
    ensure!(
        root.canonicalize()? == owner_root,
        "service status storage root mismatch"
    );
    let active = WORK.with(|slot| slot.borrow().as_ref().map(|work| make_plan(&work.grant)));
    Ok(Some(active.unwrap_or(ExecutionPlan {
        schema: airk_core::execution::ExecutionPlanSchema::V2,
        mode: ExecutionMode::Automatic,
        logical_cpus: std::thread::available_parallelism().map_or(1, usize::from),
        detected_memory_bytes: crate::limits::machine::memory_bytes(),
        requested_extraction_workers: 0,
        extraction_workers: 0,
        working_memory_bytes: 0,
        resource_slots: 0,
        coordination:
            "read-only request context: zero workers here are not service capacity; the service scheduler grants background work to jobs automatically".into(),
    })))
}

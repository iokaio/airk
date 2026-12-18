// SPDX-License-Identifier: Apache-2.0
//! Finite resident/work admission with fair project rotation and retained charges.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::{JobKind, ProjectBinding, WorkerIdentity},
    service_resources::{
        ResourceConfiguration, ResourcePreset, ResourceSnapshot, WaitReason, WorkAllowance,
    },
    workbench_scoring::{GTE_EXTRA_LANE_BYTES, GTE_FIRST_LANE_BYTES, GTE_SECOND_LANE_MIN_CPUS},
};
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

// Resident/query headroom estimate, not an OS hard limit. Per-request byte bounds
// and the configured worker broker allowance remain independently enforced.
const RESIDENT_BYTES: u64 = 512 << 20;
/// Reserve the shared encoder and simultaneous inference workspaces.
fn model_bytes(inference_threads: u16) -> u64 {
    airk_retrieval::embedding_batch::pooled_model_bytes(usize::from(inference_threads))
}
fn query_reserve_slots(limit: u64, model_threads: u16, service_bytes: u64) -> usize {
    ((limit.saturating_sub(model_bytes(model_threads) + service_bytes + WORK_BYTES))
        / RESIDENT_BYTES)
        .clamp(1, 32) as usize
}
mod resident_counts {
    /// Decision 98 guarantees two slots. Each worker still needs memory admission.
    #[derive(Clone, Copy)]
    pub(super) struct ResidentSlots(usize);

    impl ResidentSlots {
        pub(super) fn new(count: usize) -> Self {
            Self(count.max(2))
        }

        pub(super) fn get(self) -> usize {
            self.0
        }
    }
}

use resident_counts::ResidentSlots;

/// Preset caps apply to resident slots above the minimum. An explicit memory
/// override keeps the budget-derived count, subject to the same minimum.
fn resident_slots(
    configuration: &ResourceConfiguration,
    memory: Option<u64>,
    query_reserve_slots: usize,
) -> ResidentSlots {
    if configuration.memory_bytes.is_some() {
        return ResidentSlots::new(query_reserve_slots);
    }
    let gib = 1u64 << 30;
    let memory = memory.unwrap_or(0);
    let base = if memory >= 60 * gib {
        8
    } else if memory >= 30 * gib {
        4
    } else if memory >= 15 * gib {
        2
    } else {
        return ResidentSlots::new(2);
    };
    let cap = match configuration.preset {
        ResourcePreset::Responsive | ResourcePreset::Balanced => base,
        ResourcePreset::Throughput => base * 2,
    };
    ResidentSlots::new(query_reserve_slots.min(cap))
}
/// Embedding sessions in the shared inference owner. The default is a share of
/// the processors that grows with the preset; an override is used as given.
/// Both are clamped to the processors and to what the memory limit admits
/// beside the service, one job's working space and one resident worker.
fn inference_threads(
    configuration: &ResourceConfiguration,
    cpus: usize,
    limit: u64,
    service_bytes: u64,
) -> u16 {
    let default = match configuration.preset {
        ResourcePreset::Responsive => 1,
        ResourcePreset::Balanced => cpus / 4,
        ResourcePreset::Throughput => cpus / 2,
    };
    let requested = configuration
        .inference_threads
        .map_or(default, usize::from)
        .min(cpus);
    let mut threads = requested.clamp(1, airk_retrieval::embedding_batch::MAX_INFERENCE_WORKERS);
    while threads > 1
        && model_bytes(threads as u16) + service_bytes + WORK_BYTES + RESIDENT_BYTES > limit
    {
        threads -= 1;
    }
    threads as u16
}
// Main service baseline plus the bounded, independently killable source watcher.
const WORK_BYTES: u64 = 768 << 20;
const IO_BYTES_PER_SECOND: u64 = 256 << 20;
/// Actual broker capacity; native proof retention derives this same bound.
pub const MAX_OPTIONAL_RESERVATIONS: usize = 16;
const EXTRA_EXTRACTOR_BYTES: u64 = (2 * airk_ingest::ExtractionExecution::MAX_RESULT_BYTES
    + airk_ingest::ExtractionExecution::MAX_PARALLEL_SOURCE_BYTES
    + (64 << 20)) as u64;
struct Waiting {
    job: Sha256Digest,
    kind: JobKind,
    first_seen: Instant,
    sequence: u64,
}
pub struct Resources {
    configuration: ResourceConfiguration,
    cpus: usize,
    memory: Option<u64>,
    limit: u64,
    background_limit_without_optional: u64,
    service_bytes: u64,
    source_threads: u16,
    inference_threads: u16,
    /// The most inference threads granted since start; the model is charged
    /// for this many sessions.
    model_threads: u16,
    /// The ordinary budget's query reserve. It does not grant resident slots.
    query_reserve_slots: usize,
    resident_slots: ResidentSlots,
    residents: BTreeMap<ProjectBinding, WorkerIdentity>,
    running: BTreeMap<ProjectBinding, WorkAllowance>,
    waiting: BTreeMap<ProjectBinding, Waiting>,
    sequence: u64,
    last_project: Option<ProjectBinding>,
    rss: Option<u64>,
    available: Option<u64>,
    complete: bool,
    low_available_memory: bool,
    blocked: bool,
    pending_provider_drains: usize,
    provider_drain_error: bool,
    optional: Arc<Mutex<BTreeMap<Incarnation, u64>>>,
    optional_policy: Arc<std::sync::atomic::AtomicU64>,
}
/// A native owner retains this charge through synchronous execution and model
/// teardown. Delivery cancellation cannot release another owner's reservation.
pub struct OptionalReservation {
    id: Incarnation,
    bytes: u64,
    charges: Arc<Mutex<BTreeMap<Incarnation, u64>>>,
    policy: Arc<std::sync::atomic::AtomicU64>,
    released: Arc<Mutex<OptionalReleaseState>>,
}
#[derive(Default)]
struct OptionalReleaseState {
    done: bool,
    next: u64,
    waiters: BTreeMap<u64, std::task::Waker>,
}
#[derive(Clone)]
pub struct OptionalRelease(Arc<Mutex<OptionalReleaseState>>);
pub struct OptionalReleaseWait {
    state: Arc<Mutex<OptionalReleaseState>>,
    registration: Option<u64>,
}
impl OptionalRelease {
    /// Exact native charge identity, not a manifest, counter or completion claim.
    pub fn same_charge(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn wait(&self) -> OptionalReleaseWait {
        OptionalReleaseWait {
            state: self.0.clone(),
            registration: None,
        }
    }
}
impl std::future::Future for OptionalReleaseWait {
    type Output = Result<()>;
    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let this = self.get_mut();
        let mut state = match this.state.lock() {
            Ok(state) => state,
            Err(_) => {
                return std::task::Poll::Ready(Err(anyhow::anyhow!(
                    "optional release observation unavailable"
                )));
            }
        };
        if state.done {
            if let Some(id) = this.registration.take() {
                state.waiters.remove(&id);
            }
            return std::task::Poll::Ready(Ok(()));
        }
        let id = if let Some(id) = this.registration {
            id
        } else {
            if state.waiters.len() >= 16 {
                return std::task::Poll::Ready(Err(anyhow::anyhow!(
                    "optional release observer capacity exhausted"
                )));
            }
            let Some(next) = state.next.checked_add(1) else {
                return std::task::Poll::Ready(Err(anyhow::anyhow!(
                    "optional release observer identity exhausted"
                )));
            };
            state.next = next;
            this.registration = Some(next);
            next
        };
        state.waiters.insert(id, cx.waker().clone());
        std::task::Poll::Pending
    }
}
impl Drop for OptionalReleaseWait {
    fn drop(&mut self) {
        if let Some(id) = self.registration {
            self.state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .waiters
                .remove(&id);
        }
    }
}
pub struct OptionalReuse {
    id: Incarnation,
    bytes: u64,
    charges: Arc<Mutex<BTreeMap<Incarnation, u64>>>,
    policy: Arc<std::sync::atomic::AtomicU64>,
    epoch: u64,
    warm_extra_bytes: u64,
}
impl OptionalReuse {
    /// Extra unallocated host work, never a second resident model charge.
    pub fn warm_extra_bytes(&self) -> u64 {
        self.warm_extra_bytes
    }
    pub fn validate(&self, reservation: &OptionalReservation) -> Result<()> {
        ensure!(
            self.id == reservation.id
                && self.bytes == reservation.bytes
                && Arc::ptr_eq(&self.charges, &reservation.charges)
                && Arc::ptr_eq(&self.policy, &reservation.policy),
            "optional resident admission changed before native dispatch"
        );
        ensure!(
            self.charges
                .lock()
                .map_err(|_| anyhow::anyhow!("optional accounting unavailable"))?
                .get(&self.id)
                == Some(&self.bytes),
            "optional resident charge disappeared"
        );
        ensure!(
            self.policy.load(std::sync::atomic::Ordering::Acquire) == self.epoch,
            "optional resident policy changed during admission validation"
        );
        Ok(())
    }
}
impl OptionalReservation {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn release_observer(&self) -> OptionalRelease {
        OptionalRelease(self.released.clone())
    }
}
impl Drop for OptionalReservation {
    fn drop(&mut self) {
        self.charges
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.id);
        let waiters = {
            let mut state = self
                .released
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.done = true;
            std::mem::take(&mut state.waiters)
        };
        for waker in waiters.into_values() {
            waker.wake();
        }
    }
}
impl Resources {
    pub fn detect(configuration: ResourceConfiguration) -> Result<Self> {
        Self::new(
            configuration,
            std::thread::available_parallelism().map_or(1, usize::from),
            crate::limits::machine::memory_bytes(),
        )
    }
    pub fn new(
        configuration: ResourceConfiguration,
        cpus: usize,
        memory: Option<u64>,
    ) -> Result<Self> {
        configuration.validate()?;
        let cpus = cpus.clamp(1, 256);
        let (divisor, ceiling) = match configuration.preset {
            ResourcePreset::Responsive => (8, 8 << 30),
            ResourcePreset::Balanced => (4, 32 << 30),
            ResourcePreset::Throughput => (2, 64 << 30),
        };
        let ordinary_limit = configuration
            .memory_bytes
            .unwrap_or((memory.unwrap_or(2 << 30) / divisor).clamp(2 << 30, ceiling))
            .min(memory.filter(|bytes| *bytes > 0).unwrap_or(u64::MAX));
        let source_default = match configuration.preset {
            ResourcePreset::Responsive => 1,
            ResourcePreset::Balanced => (cpus / 2).max(1),
            ResourcePreset::Throughput => cpus.saturating_sub(2).max(1),
        };
        let source_threads = configuration
            .extraction_threads
            .unwrap_or(source_default.min(16) as u16)
            .min(cpus as u16);
        let service_bytes = (32 << 20) + airk_core::service_watch::watcher_memory_bytes(memory);
        let inference_threads =
            inference_threads(&configuration, cpus, ordinary_limit, service_bytes);
        let query_reserve_slots =
            query_reserve_slots(ordinary_limit, inference_threads, service_bytes);
        let first_lane = service_bytes
            + model_bytes(inference_threads)
            + query_reserve_slots.min(4) as u64 * RESIDENT_BYTES
            + GTE_FIRST_LANE_BYTES;
        let scorer_floor = first_lane
            + WORK_BYTES
            + u64::from(cpus >= GTE_SECOND_LANE_MIN_CPUS) * GTE_EXTRA_LANE_BYTES;
        // The resident cap permits two workers even when the ordinary query
        // reserve budgets only one. Keep the query-reserve floor if the extra
        // worker would take it above the half-memory guard.
        let scorer_floor = if query_reserve_slots == 1
            && memory.is_some_and(|total| scorer_floor + RESIDENT_BYTES <= total / 2)
        {
            scorer_floor + RESIDENT_BYTES
        } else {
            scorer_floor
        };
        let limit = if cfg!(feature = "local-inference")
            && configuration.memory_bytes.is_none()
            && configuration.preset == ResourcePreset::Balanced
            && scorer_floor > ordinary_limit
            && memory.is_some_and(|total| scorer_floor <= total / 2)
        {
            scorer_floor
        } else {
            ordinary_limit
        };
        // Where the ordinary budget already admitted scoring, reserve the
        // added capacity for coexistence with optional compute. Without its
        // charge, background grants use the ordinary budget as before.
        let background_limit_without_optional = if first_lane <= ordinary_limit {
            ordinary_limit
        } else {
            limit
        };
        let resident_slots = resident_slots(&configuration, memory, query_reserve_slots);
        Ok(Self {
            configuration,
            cpus,
            memory,
            limit,
            background_limit_without_optional,
            service_bytes,
            source_threads,
            inference_threads,
            model_threads: inference_threads,
            query_reserve_slots,
            resident_slots,
            residents: BTreeMap::new(),
            running: BTreeMap::new(),
            waiting: BTreeMap::new(),
            sequence: 0,
            last_project: None,
            rss: None,
            available: None,
            complete: false,
            low_available_memory: false,
            blocked: false,
            pending_provider_drains: 0,
            provider_drain_error: false,
            optional: Arc::new(Mutex::new(BTreeMap::new())),
            optional_policy: Arc::new(std::sync::atomic::AtomicU64::new(1)),
        })
    }
    pub fn reconfigure(&mut self, configuration: ResourceConfiguration) -> Result<()> {
        let proposed = Self::new(configuration, self.cpus, self.memory)?;
        // Existing charges remain in place; a lower limit stops new grants until drain.
        self.optional_policy
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        self.configuration = proposed.configuration;
        self.limit = proposed.limit;
        self.background_limit_without_optional = proposed.background_limit_without_optional;
        self.source_threads = proposed.source_threads;
        self.inference_threads = proposed.inference_threads;
        // Sessions already created stay charged: the shared owner releases idle
        // sessions only at its next batch, which this policy cannot observe.
        self.model_threads = self.model_threads.max(proposed.inference_threads);
        self.query_reserve_slots = query_reserve_slots(
            self.background_limit_without_optional,
            self.model_threads,
            self.service_bytes,
        );
        self.resident_slots =
            resident_slots(&self.configuration, self.memory, self.query_reserve_slots);
        Ok(())
    }
    fn optional_reserved(&self) -> u64 {
        self.optional
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .sum()
    }
    fn reserved(&self) -> u64 {
        self.reserved_without_optional() + self.optional_reserved()
    }
    fn reserved_without_optional(&self) -> u64 {
        model_bytes(self.model_threads)
            + self.service_bytes
            + self.residents.len() as u64 * RESIDENT_BYTES
            + self
                .running
                .values()
                .map(|grant| grant.working_memory_bytes)
                .sum::<u64>()
    }
    fn pressure(&self) -> bool {
        self.reserved() > self.limit
            || self.rss.is_some_and(|rss| rss >= self.limit)
            || self.low_available_memory
    }
    /// Called only by the resource admission actor alongside ordinary grants.
    /// Unknown OS headroom is an honest refusal for optional native compute.
    pub fn reserve_optional(
        &self,
        id: Incarnation,
        bytes: u64,
        fresh_available: Option<u64>,
    ) -> Result<OptionalReservation> {
        ensure!(
            bytes > 0 && bytes <= 64u64 << 30,
            "invalid optional memory reservation"
        );
        ensure!(
            fresh_available.is_some_and(|available| available >= bytes.saturating_add(256 << 20)),
            "optional compute has no observed OS headroom"
        );
        ensure!(
            self.work_headroom(bytes),
            "optional compute exceeds service resource policy"
        );
        let mut charges = self
            .optional
            .lock()
            .map_err(|_| anyhow::anyhow!("optional resource accounting unavailable"))?;
        ensure!(
            charges.len() < MAX_OPTIONAL_RESERVATIONS && !charges.contains_key(&id),
            "optional resource reservation unavailable"
        );
        charges.insert(id, bytes);
        Ok(OptionalReservation {
            id,
            bytes,
            charges: self.optional.clone(),
            policy: self.optional_policy.clone(),
            released: Arc::new(Mutex::new(OptionalReleaseState::default())),
        })
    }
    /// Reuse the actual resident peak charge; no second model allocation is
    /// admitted for a serialized score on that same native session.
    pub fn reuse_optional(
        &self,
        reservation: &OptionalReservation,
        fresh_available: Option<u64>,
    ) -> Result<OptionalReuse> {
        self.reuse_optional_with_extra(reservation, reservation.bytes, fresh_available)
    }
    /// Native variant-specific extra host demand reuses its existing peak charge.
    pub fn reuse_optional_with_extra(
        &self,
        reservation: &OptionalReservation,
        warm_extra_bytes: u64,
        fresh_available: Option<u64>,
    ) -> Result<OptionalReuse> {
        ensure!(
            warm_extra_bytes <= reservation.bytes,
            "warm extra exceeds admitted resident peak"
        );
        ensure!(
            Arc::ptr_eq(&self.optional, &reservation.charges),
            "optional reservation belongs to another resource owner"
        );
        ensure!(
            self.optional
                .lock()
                .map_err(|_| anyhow::anyhow!("optional accounting unavailable"))?
                .get(&reservation.id)
                == Some(&reservation.bytes),
            "optional resident charge no longer exists"
        );
        ensure!(
            fresh_available
                .is_some_and(|available| available >= warm_extra_bytes.saturating_add(256 << 20)),
            "resident optional compute has no fresh observed OS headroom"
        );
        ensure!(
            self.work_headroom(0),
            "resident optional compute exceeds current service policy"
        );
        Ok(OptionalReuse {
            id: reservation.id,
            bytes: reservation.bytes,
            charges: self.optional.clone(),
            policy: self.optional_policy.clone(),
            warm_extra_bytes,
            epoch: self
                .optional_policy
                .load(std::sync::atomic::Ordering::Acquire),
        })
    }
    fn headroom(&self, additional: u64) -> bool {
        self.headroom_under(self.reserved(), additional, self.limit)
    }
    fn headroom_under(&self, reserved: u64, additional: u64, limit: u64) -> bool {
        !self.blocked
            && !self.low_available_memory
            && self.rss.is_none_or(|rss| rss < self.limit)
            && reserved
                .max(self.rss.unwrap_or(0))
                .saturating_add(additional)
                <= limit
    }
    // Background extraction must leave room for four query workers where the
    // configured budget can support them plus one minimum background grant.
    fn query_headroom(&self) -> u64 {
        let target = self.query_reserve_slots.min(4);
        target.saturating_sub(self.residents.len()) as u64 * RESIDENT_BYTES
    }
    fn work_headroom(&self, additional: u64) -> bool {
        self.headroom(additional.saturating_add(self.query_headroom()))
    }
    fn background_headroom(&self, additional: u64) -> bool {
        let optional = self.optional_reserved();
        let limit = self
            .limit
            .min(self.background_limit_without_optional + optional);
        self.headroom_under(
            self.reserved_without_optional() + optional,
            additional.saturating_add(self.query_headroom()),
            limit,
        )
    }
    fn io_reserved(&self) -> u64 {
        self.running
            .values()
            .map(|grant| grant.background_io_bytes_per_second)
            .sum()
    }
    pub fn block_admission(&mut self, blocked: bool) {
        if self.blocked != blocked {
            self.optional_policy
                .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
        self.blocked = blocked;
    }
    pub fn observe(&mut self, rss: Option<u64>, available: Option<u64>, complete: bool) {
        let reusable_before = self.work_headroom(0);
        self.rss = rss;
        self.available = available;
        self.complete = complete;
        let low = (self.memory.unwrap_or(4 << 30) / 32).clamp(128 << 20, 2 << 30);
        self.low_available_memory = available.is_some_and(|bytes| {
            bytes
                < if self.low_available_memory {
                    low * 2
                } else {
                    low
                }
        });
        if reusable_before && !self.work_headroom(0) {
            self.optional_policy
                .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
    }
    pub fn may_start_resident(&self) -> bool {
        self.residents.len() < self.resident_slots.get() && self.headroom(RESIDENT_BYTES)
    }
    pub fn resident_wait_reason(&self) -> Option<WaitReason> {
        if self.blocked {
            Some(WaitReason::ResourcePolicy)
        } else if self.pressure() {
            Some(WaitReason::MemoryPressure)
        } else if self.residents.len() >= self.resident_slots.get() {
            Some(WaitReason::ResidentCapacity)
        } else if !self.headroom(RESIDENT_BYTES) {
            Some(WaitReason::MemoryBudget)
        } else {
            None
        }
    }
    /// Explain admission for a project whose pending work the caller has observed.
    pub fn work_wait_reason(&self, project: ProjectBinding) -> Option<WaitReason> {
        if self.running.contains_key(&project) {
            return None;
        }
        if !self.residents.contains_key(&project) {
            return Some(
                self.resident_wait_reason()
                    .unwrap_or(WaitReason::WorkerStarting),
            );
        }
        if self.blocked {
            return Some(WaitReason::ResourcePolicy);
        }
        if self.pressure() {
            return Some(WaitReason::MemoryPressure);
        }
        if self
            .running
            .values()
            .map(|grant| grant.extraction_threads)
            .sum::<u16>()
            >= self.source_threads
        {
            return Some(WaitReason::ExtractionCapacity);
        }
        if !self.background_headroom(WORK_BYTES) {
            return Some(WaitReason::MemoryBudget);
        }
        if IO_BYTES_PER_SECOND.saturating_sub(self.io_reserved()) < 1 << 20 {
            return Some(WaitReason::BackgroundIoCapacity);
        }
        Some(WaitReason::Scheduler)
    }
    pub fn resident_started(&mut self, identity: WorkerIdentity) -> Result<()> {
        ensure!(
            !self.residents.contains_key(&identity.project) && self.may_start_resident(),
            "service resident capacity busy"
        );
        self.residents.insert(identity.project, identity);
        Ok(())
    }
    /// Only a confirmed process exit may return a resident and any unacknowledged work.
    pub fn process_exited(&mut self, identity: WorkerIdentity) -> Result<()> {
        ensure!(
            self.residents.get(&identity.project) == Some(&identity),
            "foreign service resource exit"
        );
        self.residents.remove(&identity.project);
        self.running.remove(&identity.project);
        Ok(())
    }
    pub fn pending(
        &mut self,
        project: ProjectBinding,
        job: Sha256Digest,
        kind: JobKind,
        now: Instant,
    ) -> Result<()> {
        ensure!(
            self.waiting.len() < 1024 || self.waiting.contains_key(&project),
            "service waiting-project bound exceeded"
        );
        if self
            .waiting
            .get(&project)
            .is_some_and(|waiting| waiting.job == job)
        {
            return Ok(());
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("service scheduling sequence exhausted"))?;
        self.waiting.insert(
            project,
            Waiting {
                job,
                kind,
                first_seen: now,
                sequence: self.sequence,
            },
        );
        Ok(())
    }
    pub fn forget_pending(&mut self, project: ProjectBinding) {
        self.waiting.remove(&project);
    }
    pub fn running(&self, project: ProjectBinding) -> Option<&WorkAllowance> {
        self.running.get(&project)
    }
    pub fn next(&mut self, now: Instant) -> Result<Option<WorkAllowance>> {
        let used = self
            .running
            .values()
            .map(|grant| grant.extraction_threads)
            .sum::<u16>();
        let io_available = IO_BYTES_PER_SECOND.saturating_sub(self.io_reserved());
        if used >= self.source_threads
            || !self.background_headroom(WORK_BYTES)
            || io_available < 1 << 20
        {
            return Ok(None);
        }
        let candidate = self
            .waiting
            .iter()
            .filter(|(project, _)| {
                self.residents.contains_key(project) && !self.running.contains_key(project)
            })
            .min_by_key(|(project, waiting)| {
                let aged =
                    now.saturating_duration_since(waiting.first_seen) >= Duration::from_secs(5);
                let rank = if aged {
                    0
                } else {
                    match waiting.kind {
                        JobKind::Index
                        | JobKind::Rebuild
                        | JobKind::Recover
                        | JobKind::Repair
                        | JobKind::Configure => 1,
                        JobKind::Reconcile => 2,
                        JobKind::Vectors | JobKind::ModelSetup => 3,
                        JobKind::Inspect | JobKind::PlanInspect | JobKind::Verify => 4,
                        JobKind::Maintain => 5,
                    }
                };
                (rank, Some(**project) == self.last_project, waiting.sequence)
            })
            .map(|(project, _)| *project);
        let Some(project) = candidate else {
            return Ok(None);
        };
        let waiting = self
            .waiting
            .remove(&project)
            .expect("selected waiting project");
        let mut threads = ((self.source_threads - used)
            / (self.waiting.len().min(u16::MAX as usize) as u16 + 1))
            .clamp(1, 4);
        while threads > 1
            && !self
                .background_headroom(WORK_BYTES + u64::from(threads - 1) * EXTRA_EXTRACTOR_BYTES)
        {
            threads -= 1;
        }
        let grant = WorkAllowance {
            id: crate::service_broker::new_instance_id()?,
            identity: self.residents[&project],
            job: waiting.job,
            extraction_threads: threads,
            inference_threads: self.inference_threads,
            working_memory_bytes: WORK_BYTES + u64::from(threads - 1) * EXTRA_EXTRACTOR_BYTES,
            background_io_bytes_per_second: self
                .configuration
                .background_io_bytes_per_second
                .unwrap_or(match self.configuration.preset {
                    ResourcePreset::Responsive => 8 << 20,
                    ResourcePreset::Balanced => 64 << 20,
                    ResourcePreset::Throughput => 128 << 20,
                })
                .min(io_available),
            ttl_ms: 300_000,
        };
        grant.validate()?;
        self.last_project = Some(project);
        self.running.insert(project, grant.clone());
        Ok(Some(grant))
    }
    /// Expiry/timeout alone never invokes this acknowledgement.
    pub fn finished(&mut self, identity: WorkerIdentity, id: Incarnation) -> Result<()> {
        ensure!(
            self.running
                .get(&identity.project)
                .is_some_and(|grant| grant.identity == identity && grant.id == id),
            "foreign service work completion"
        );
        self.running.remove(&identity.project);
        Ok(())
    }
    pub fn snapshot(&self) -> ResourceSnapshot {
        ResourceSnapshot {
            configuration: self.configuration.clone(),
            logical_cpus: self.cpus,
            detected_memory_bytes: self.memory,
            resident_limit: self.resident_slots.get(),
            resident_workers: self.residents.len(),
            extraction_threads_limit: self.source_threads,
            inference_threads_limit: self.inference_threads,
            extraction_threads_reserved: self
                .running
                .values()
                .map(|grant| grant.extraction_threads)
                .sum(),
            memory_limit_bytes: self.limit,
            memory_reserved_bytes: self.reserved(),
            query_headroom_bytes: self.query_headroom(),
            background_io_limit_bytes_per_second: IO_BYTES_PER_SECOND,
            background_io_reserved_bytes_per_second: self.io_reserved(),
            observed_rss_bytes: self.rss,
            available_memory_bytes: self.available,
            telemetry_complete: self.complete,
            pending_provider_drains: self.pending_provider_drains,
            provider_drain_error: self.provider_drain_error,
            pressure: self.pressure(),
            running_jobs: self.running.len(),
            waiting_projects: self.waiting.len(),
        }
    }
    pub fn observe_provider_drains(&mut self, pending: usize, error: bool) {
        self.pending_provider_drains = pending;
        self.provider_drain_error = error;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn optional_reservations_share_ordinary_admission_and_require_observed_headroom()
    -> anyhow::Result<()> {
        use super::*;
        let mut resources = Resources::new(ResourceConfiguration::default(), 8, Some(64 << 30))?;
        let id = Incarnation::from_bytes([9; 16]);
        let before = resources.reserved();
        assert!(resources.reserve_optional(id, 128 << 20, None).is_err());
        assert!(
            resources
                .reserve_optional(id, 128 << 20, Some(256 << 20))
                .is_err()
        );
        let charge = resources.reserve_optional(id, 128 << 20, Some(8 << 30))?;
        assert_eq!(resources.reserved(), before + (128 << 20));
        assert!(resources.reserve_optional(id, 1, Some(8 << 30)).is_err());
        resources.block_admission(true);
        assert!(
            resources
                .reserve_optional(Incarnation::from_bytes([8; 16]), 1, Some(8 << 30))
                .is_err()
        );
        drop(charge);
        assert_eq!(resources.reserved(), before);
        Ok(())
    }
    #[test]
    fn reuse_observation_closure_invalidates_admission_but_healthy_samples_preserve_it()
    -> Result<()> {
        let mut resources = Resources::new(ResourceConfiguration::default(), 32, Some(128 << 30))?;
        resources.observe(Some(2 << 30), Some(80 << 30), true);
        let resident = resources.reserve_optional(
            Incarnation::from_bytes([94; 16]),
            27 << 30,
            Some(80 << 30),
        )?;
        let admission = resources.reuse_optional(&resident, Some(80 << 30))?;
        resources.observe(Some(3 << 30), Some(80 << 30), true);
        admission.validate(&resident)?;
        resources.observe(Some(33 << 30), Some(80 << 30), true);
        assert!(
            admission.validate(&resident).is_err(),
            "large OS availability does not override current process-policy pressure"
        );
        assert!(resources.reuse_optional(&resident, Some(80 << 30)).is_err());
        resources.observe(Some(3 << 30), Some(80 << 30), true);
        assert!(
            admission.validate(&resident).is_err(),
            "pressure recovery never revives an old queued admission"
        );
        let renewed = resources.reuse_optional(&resident, Some(80 << 30))?;
        renewed.validate(&resident)?;
        resources.observe(Some(3 << 30), Some(64 << 20), true);
        assert!(
            renewed.validate(&resident).is_err(),
            "low-available-memory pressure also closes admission"
        );
        Ok(())
    }
    #[test]
    fn inference_threads_follow_preset_processors_and_memory() -> Result<()> {
        let threads = |preset, inference_threads, cpus, memory: u64| -> Result<u16> {
            let configuration = ResourceConfiguration {
                preset,
                inference_threads,
                ..Default::default()
            };
            Ok(Resources::new(configuration, cpus, Some(memory))?
                .snapshot()
                .inference_threads_limit)
        };
        let gib = 1u64 << 30;
        use ResourcePreset::{Balanced, Responsive, Throughput};
        assert_eq!(threads(Responsive, None, 64, 128 * gib)?, 1);
        assert_eq!(threads(Balanced, None, 64, 128 * gib)?, 16);
        assert_eq!(threads(Throughput, None, 64, 128 * gib)?, 32);
        assert_eq!(threads(Throughput, None, 256, 128 * gib)?, 32, "capped");
        assert_eq!(threads(Balanced, None, 2, 128 * gib)?, 1, "at least one");
        assert_eq!(threads(Balanced, Some(32), 8, 128 * gib)?, 8, "CPU clamp");
        assert_eq!(threads(Responsive, Some(12), 64, 128 * gib)?, 12);
        // Memory: Balanced on 16 GiB has a 4 GiB limit. Beside the service,
        // one job and one resident (288 + 768 + 512 MiB), the model may take
        // 2,528 MiB: the encoder and up to 22 additional lanes.
        assert_eq!(threads(Balanced, None, 64, 16 * gib)?, 16);
        assert_eq!(threads(Balanced, Some(32), 64, 16 * gib)?, 23);
        // At 2 GiB the service can admit three compute lanes.
        assert_eq!(threads(Throughput, None, 64, 2 * gib)?, 3);
        // The first lane includes the shared encoder.
        let one = Resources::new(
            ResourceConfiguration {
                inference_threads: Some(1),
                ..Default::default()
            },
            64,
            Some(128 * gib),
        )?;
        let model = |resources: &Resources| resources.reserved() - resources.service_bytes;
        assert_eq!(model(&one), 384 << 20);
        let sixteen = Resources::new(ResourceConfiguration::default(), 64, Some(128 * gib))?;
        assert_eq!(model(&sixteen), (384 + 15 * 96) << 20);
        assert_eq!(
            sixteen.snapshot().memory_reserved_bytes,
            sixteen.reserved(),
            "the snapshot discloses the session charge"
        );
        // Lowering the setting grants fewer threads at once but keeps the
        // charge for sessions that may already exist.
        let mut lowered = sixteen;
        lowered.reconfigure(ResourceConfiguration {
            inference_threads: Some(2),
            ..Default::default()
        })?;
        assert_eq!(lowered.snapshot().inference_threads_limit, 2);
        assert_eq!(model(&lowered), (384 + 15 * 96) << 20);
        lowered.reconfigure(ResourceConfiguration {
            inference_threads: Some(20),
            ..Default::default()
        })?;
        assert_eq!(model(&lowered), (384 + 19 * 96) << 20);
        Ok(())
    }
    #[test]
    fn optional_release_observer_wakes_only_after_last_actual_charge_owner_drops() -> Result<()> {
        use std::{
            future::Future,
            sync::atomic::{AtomicUsize, Ordering},
            task::{Context, Poll, Wake, Waker},
        };
        struct Signal(AtomicUsize);
        impl Wake for Signal {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let resources = Resources::new(ResourceConfiguration::default(), 32, Some(128 << 30))?;
        let before = resources.reserved();
        let resident = Arc::new(resources.reserve_optional(
            Incarnation::from_bytes([93; 16]),
            27 << 30,
            Some(64 << 30),
        )?);
        let observer = resident.release_observer();
        let actual_completion = resident.clone();
        let signal = Arc::new(Signal(AtomicUsize::new(0)));
        let waker = Waker::from(signal.clone());
        let mut context = Context::from_waker(&waker);
        let mut wait = Box::pin(observer.wait());
        assert!(matches!(wait.as_mut().poll(&mut context), Poll::Pending));
        drop(resident);
        assert_eq!(signal.0.load(Ordering::SeqCst), 0);
        assert_eq!(resources.reserved(), before + (27 << 30));
        drop(actual_completion);
        assert_eq!(resources.reserved(), before);
        assert_eq!(signal.0.load(Ordering::SeqCst), 1);
        assert!(matches!(
            wait.as_mut().poll(&mut context),
            Poll::Ready(Ok(()))
        ));
        // The observer itself never kept the charge alive.
        assert_eq!(resources.reserved(), before);
        Ok(())
    }
    #[test]
    fn default_32_gib_reuses_one_27_gib_peak_through_completion_and_refuses_foreign_or_stale_admission()
    -> Result<()> {
        let mut resources = Resources::new(ResourceConfiguration::default(), 32, Some(128 << 30))?;
        assert_eq!(resources.snapshot().memory_limit_bytes, 32 << 30);
        let before = resources.reserved();
        let resident = Arc::new(resources.reserve_optional(
            Incarnation::from_bytes([91; 16]),
            27 << 30,
            Some(64 << 30),
        )?);
        assert_eq!(resources.reserved(), before + (27 << 30));
        let admission = resources.reuse_optional(&resident, Some(64 << 30))?;
        admission.validate(&resident)?;
        assert_eq!(
            resources.reserved(),
            before + (27 << 30),
            "score reuses the already charged maximum peak"
        );
        assert!(
            resources
                .reserve_optional(Incarnation::from_bytes([92; 16]), 27 << 30, Some(64 << 30))
                .is_err(),
            "a different concurrently warming model needs its own full peak"
        );
        assert!(
            !resources.work_headroom(6 << 30),
            "ordinary work cannot consume the protected peak"
        );
        assert!(resources.reuse_optional(&resident, None).is_err());
        let foreign = Resources::new(ResourceConfiguration::default(), 32, Some(128 << 30))?;
        assert!(foreign.reuse_optional(&resident, Some(64 << 30)).is_err());
        resources.reconfigure(ResourceConfiguration {
            memory_bytes: Some(16 << 30),
            ..Default::default()
        })?;
        assert!(
            admission.validate(&resident).is_err(),
            "queued work cannot carry an obsolete resource-policy proof"
        );
        assert!(resources.reuse_optional(&resident, Some(64 << 30)).is_err());
        let actual_completion = resident.clone();
        drop(resident);
        assert_eq!(
            resources.reserved(),
            before + (27 << 30),
            "delivery cancellation cannot release actual native ownership"
        );
        drop(actual_completion);
        assert_eq!(resources.reserved(), before);
        Ok(())
    }
    use super::*;
    pub(super) fn identity(n: u8) -> WorkerIdentity {
        WorkerIdentity {
            service: Incarnation::from_bytes([1; 16]),
            worker: Incarnation::from_bytes([n; 16]),
            project: Sha256Digest::from_bytes([n; 32]),
            fencing_generation: 1,
        }
    }
    fn resources() -> Result<Resources> {
        Resources::new(
            ResourceConfiguration {
                extraction_threads: Some(1),
                memory_bytes: Some(8 << 30),
                ..Default::default()
            },
            8,
            Some(16 << 30),
        )
    }
    #[test]
    fn resident_slots_constructor_enforces_the_minimum() {
        for input in 0..=32 {
            assert_eq!(
                ResidentSlots::new(input).get(),
                if input < 2 { 2 } else { input }
            );
        }
        assert_eq!(ResidentSlots::new(usize::MAX).get(), usize::MAX);
    }

    #[test]
    fn low_cpu_and_memory_defaults_allow_a_second_resident() -> Result<()> {
        for cpus in [1, 2] {
            for preset in [
                ResourcePreset::Responsive,
                ResourcePreset::Balanced,
                ResourcePreset::Throughput,
            ] {
                let configuration = ResourceConfiguration {
                    preset,
                    ..Default::default()
                };
                for memory in [None, Some(7 << 30), Some(8 << 30)] {
                    let mut policy = Resources::new(configuration.clone(), cpus, memory)?;
                    assert_eq!(policy.snapshot().resident_limit, 2);
                    policy.resident_started(identity(2))?;
                    policy.resident_started(identity(3))?;
                    assert_eq!(policy.snapshot().resident_workers, 2);
                    assert_eq!(
                        policy.resident_wait_reason(),
                        Some(WaitReason::ResidentCapacity)
                    );
                }
                let policy = Resources::new(configuration, cpus, Some(1 << 30))?;
                assert_eq!(policy.snapshot().resident_limit, 2);
                assert_eq!(
                    policy.resident_wait_reason(),
                    Some(WaitReason::MemoryBudget)
                );
            }
        }
        Ok(())
    }

    #[test]
    fn memory_override_raises_the_slot_count_without_raising_the_byte_limit() -> Result<()> {
        let mut policy = Resources::new(
            ResourceConfiguration {
                memory_bytes: Some(1536 << 20),
                ..Default::default()
            },
            2,
            Some(8 << 30),
        )?;
        assert_eq!(policy.snapshot().resident_limit, 2);
        assert_eq!(policy.snapshot().memory_limit_bytes, 1536 << 20);
        let first = identity(2);
        let second = identity(3);
        policy.resident_started(first)?;
        let now = Instant::now();
        policy.pending(second.project, second.project, JobKind::Index, now)?;
        assert_eq!(policy.snapshot().waiting_projects, 1);
        assert_eq!(
            policy.work_wait_reason(second.project),
            Some(WaitReason::MemoryBudget)
        );
        assert!(policy.resident_started(second).is_err());
        assert!(policy.next(now)?.is_none());

        policy.reconfigure(ResourceConfiguration {
            memory_bytes: Some(2 << 30),
            ..Default::default()
        })?;
        assert_eq!(policy.snapshot().resident_limit, 2);
        policy.resident_started(second)?;
        assert_eq!(policy.snapshot().resident_workers, 2);
        Ok(())
    }

    #[test]
    fn reconfigure_keeps_the_minimum_when_a_budget_shrinks() -> Result<()> {
        let mut policy = Resources::new(
            ResourceConfiguration {
                preset: ResourcePreset::Throughput,
                ..Default::default()
            },
            2,
            Some(16 << 30),
        )?;
        assert_eq!(policy.snapshot().resident_limit, 4);
        let first = identity(2);
        policy.resident_started(first)?;
        let reserved = policy.snapshot().memory_reserved_bytes;
        policy.reconfigure(ResourceConfiguration {
            memory_bytes: Some(1 << 30),
            ..Default::default()
        })?;
        assert_eq!(policy.snapshot().resident_limit, 2);
        assert_eq!(policy.snapshot().resident_workers, 1);
        assert_eq!(policy.snapshot().memory_reserved_bytes, reserved);
        assert_eq!(
            policy.resident_wait_reason(),
            Some(WaitReason::MemoryPressure)
        );
        policy.process_exited(first)?;
        assert_eq!(
            policy.resident_wait_reason(),
            Some(WaitReason::MemoryBudget)
        );
        Ok(())
    }

    #[test]
    fn balanced_scales_to_four_concurrent_projects_and_preserves_query_headroom() -> Result<()> {
        let mut policy = Resources::new(ResourceConfiguration::default(), 64, Some(128 << 30))?;
        assert_eq!(policy.snapshot().memory_limit_bytes, 32 << 30);
        let now = Instant::now();
        // Start work before opening subsequent projects, as real windows do.
        for n in 2..6 {
            let worker = identity(n);
            policy.resident_started(worker)?;
            policy.pending(worker.project, worker.project, JobKind::Index, now)?;
            let grant = policy.next(now)?.unwrap();
            assert_eq!(grant.extraction_threads, 4);
            assert_eq!(grant.background_io_bytes_per_second, 64 << 20);
        }
        let snapshot = policy.snapshot();
        assert_eq!(snapshot.running_jobs, 4);
        assert_eq!(snapshot.extraction_threads_reserved, 16);
        assert_eq!(snapshot.background_io_reserved_bytes_per_second, 256 << 20);
        // The 64-processor default grants 16 embedding sessions; apart from
        // their added model charge the reservation is what it was with one.
        assert_eq!(snapshot.inference_threads_limit, 16);
        assert!(snapshot.memory_reserved_bytes - (model_bytes(16) - model_bytes(1)) < 16 << 30);
        // With a smaller override, reduce extraction parallelism before using
        // capacity reserved for the remaining query workers.
        let mut small = Resources::new(
            ResourceConfiguration {
                memory_bytes: Some(4 << 30),
                ..Default::default()
            },
            64,
            Some(128 << 30),
        )?;
        let worker = identity(2);
        small.resident_started(worker)?;
        small.pending(worker.project, worker.project, JobKind::Index, now)?;
        small.next(now)?.unwrap();
        for n in 3..=small.query_reserve_slots.min(4) as u8 + 1 {
            small.resident_started(identity(n))?;
        }
        Ok(())
    }
    #[cfg(feature = "local-inference")]
    #[test]
    fn small_balanced_host_can_admit_scorer_and_keep_ordinary_headroom() -> Result<()> {
        let available = Some(4 << 30);
        let id = Incarnation::from_bytes([33; 16]);
        let mut default = Resources::new(ResourceConfiguration::default(), 3, Some(7 << 30))?;
        let snapshot = default.snapshot();
        assert_eq!(snapshot.memory_limit_bytes, 3104 << 20);
        assert_eq!(snapshot.memory_reserved_bytes, 544 << 20);
        assert_eq!(snapshot.resident_limit, 2);
        assert_eq!(snapshot.query_headroom_bytes, 512 << 20);
        assert!(default.reserve_optional(id, 1280 << 20, None).is_err());
        assert!(
            default
                .reserve_optional(id, 1280 << 20, Some((1536 << 20) - 1))
                .is_err()
        );
        let scorer = default.reserve_optional(id, 1280 << 20, available)?;
        assert!(default.may_start_resident());
        assert!(default.work_headroom(768 << 20));
        default.reconfigure(ResourceConfiguration {
            memory_bytes: Some(2 << 30),
            ..Default::default()
        })?;
        assert_eq!(default.snapshot().memory_limit_bytes, 2 << 30);
        drop(scorer);
        assert!(default.reserve_optional(id, 1280 << 20, available).is_err());

        let larger_pool = Resources::new(ResourceConfiguration::default(), 8, Some(7 << 30))?;
        assert_eq!(larger_pool.snapshot().memory_limit_bytes, 3456 << 20);
        let _two_lanes = larger_pool.reserve_optional(id, 1536 << 20, available)?;
        assert!(larger_pool.work_headroom(768 << 20));

        let smaller = Resources::new(ResourceConfiguration::default(), 3, Some(6 << 30))?;
        assert_eq!(smaller.snapshot().memory_limit_bytes, 2 << 30);
        Ok(())
    }

    #[cfg(feature = "local-inference")]
    #[test]
    fn small_balanced_host_grants_both_residents_work_with_warm_scorer() -> Result<()> {
        let mut resources = Resources::new(ResourceConfiguration::default(), 6, Some(8 << 30))?;
        let _scorer = resources.reserve_optional(
            Incarnation::from_bytes([33; 16]),
            1280 << 20,
            Some(4 << 30),
        )?;
        let first = identity(1);
        let second = identity(2);
        resources.resident_started(first)?;
        resources.resident_started(second)?;
        let now = Instant::now();
        resources.pending(first.project, first.project, JobKind::ModelSetup, now)?;
        resources.pending(second.project, second.project, JobKind::ModelSetup, now)?;
        let snapshot = resources.snapshot();
        assert_eq!(snapshot.resident_limit, 2);
        assert_eq!(snapshot.resident_workers, 2);
        assert_eq!(snapshot.query_headroom_bytes, 0);
        assert_eq!(snapshot.memory_reserved_bytes, 2848 << 20);

        let grant = resources
            .next(now)?
            .expect("two resident projects and the warm scorer must leave room for a job");
        assert_eq!(snapshot.memory_limit_bytes, 3616 << 20);
        assert_eq!(grant.identity, first);
        assert_eq!(grant.job, first.project);
        assert_eq!(grant.working_memory_bytes, 768 << 20);
        assert!(resources.next(now)?.is_none());

        resources.finished(first, grant.id)?;
        let grant = resources
            .next(now)?
            .expect("the second project can run after the first releases its grant");
        assert_eq!(grant.identity, second);
        assert_eq!(grant.job, second.project);
        assert_eq!(grant.working_memory_bytes, 768 << 20);
        resources.finished(second, grant.id)?;
        assert_eq!(resources.snapshot().memory_reserved_bytes, 2848 << 20);
        assert!(resources.next(now)?.is_none());
        Ok(())
    }

    #[cfg(feature = "local-inference")]
    #[test]
    fn hosted_linux_balanced_budget_grants_background_work_with_warm_scorer() -> Result<()> {
        // Hosted job 150103992423 reported 16,760,320,000 bytes. At four
        // CPUs, the old 4,190,080,000-byte ceiling fit the scorer and query
        // reserve with only 2,331,456 bytes to spare.
        let mut resources =
            Resources::new(ResourceConfiguration::default(), 4, Some(16_760_320_000))?;
        let now = Instant::now();
        let worker = identity(2);
        resources.resident_started(worker)?;
        let _scorer = resources.reserve_optional(
            Incarnation::from_bytes([33; 16]),
            1280 << 20,
            Some(4 << 30),
        )?;
        resources.pending(worker.project, worker.project, JobKind::Index, now)?;
        let grant = resources
            .next(now)?
            .expect("an admitted scorer must leave room for the indexing grant");
        assert_eq!(grant.identity, worker);
        assert_eq!(grant.working_memory_bytes, 768 << 20);
        assert_eq!(grant.extraction_threads, 1);
        assert_eq!(resources.snapshot().query_headroom_bytes, 1536 << 20);
        assert_eq!(resources.snapshot().memory_limit_bytes, 4_993_054_912);
        Ok(())
    }

    #[test]
    fn available_memory_hysteresis_and_aggregate_pacing_retain_running_grants() -> Result<()> {
        let mut policy = Resources::new(
            ResourceConfiguration {
                extraction_threads: Some(64),
                // A valid byte-level override can leave less than one MiB/s.
                // Do not issue an invalid tiny grant to the second project.
                background_io_bytes_per_second: Some((256 << 20) - 1),
                ..Default::default()
            },
            64,
            Some(128 << 30),
        )?;
        let now = Instant::now();
        for n in 2..4 {
            let worker = identity(n);
            policy.resident_started(worker)?;
            policy.pending(worker.project, worker.project, JobKind::Index, now)?;
        }
        let grant = policy.next(now)?.unwrap();
        assert!(policy.next(now)?.is_none());
        assert_eq!(
            policy.work_wait_reason(identity(3).project),
            Some(WaitReason::BackgroundIoCapacity)
        );
        policy.observe(None, Some(1 << 30), true);
        assert!(policy.snapshot().pressure);
        policy.observe(None, Some(3 << 30), true);
        assert!(policy.snapshot().pressure);
        assert_eq!(policy.running(identity(2).project).unwrap().id, grant.id);
        policy.observe(None, Some(5 << 30), true);
        assert!(!policy.snapshot().pressure);
        policy.finished(identity(2), grant.id)?;
        assert_eq!(policy.next(now)?.unwrap().identity, identity(3));
        Ok(())
    }
    #[test]
    fn wait_reasons_follow_actual_admission_without_returning_running_capacity() -> Result<()> {
        let mut policy = resources()?;
        let a = identity(2);
        let b = identity(3);
        let now = Instant::now();
        assert_eq!(
            policy.work_wait_reason(a.project),
            Some(WaitReason::WorkerStarting)
        );
        policy.resident_started(a)?;
        policy.resident_started(b)?;
        policy.pending(a.project, a.project, JobKind::Index, now)?;
        policy.pending(b.project, b.project, JobKind::Index, now)?;
        assert_eq!(
            policy.work_wait_reason(a.project),
            Some(WaitReason::Scheduler)
        );
        let grant = policy.next(now)?.unwrap();
        assert_eq!(policy.work_wait_reason(a.project), None);
        assert_eq!(
            policy.work_wait_reason(b.project),
            Some(WaitReason::ExtractionCapacity)
        );
        assert!(policy.next(now)?.is_none());
        policy.observe(Some(8 << 30), None, true);
        assert_eq!(
            policy.work_wait_reason(b.project),
            Some(WaitReason::MemoryPressure)
        );
        policy.block_admission(true);
        assert_eq!(
            policy.work_wait_reason(b.project),
            Some(WaitReason::ResourcePolicy)
        );
        assert_eq!(policy.running(a.project).unwrap().id, grant.id);
        policy.block_admission(false);
        policy.observe(None, None, false);
        policy.finished(a, grant.id)?;
        assert_eq!(policy.next(now)?.unwrap().identity, b);
        let mut small = Resources::new(
            ResourceConfiguration {
                memory_bytes: Some(1 << 30),
                ..Default::default()
            },
            2,
            Some(8 << 30),
        )?;
        assert_eq!(small.resident_wait_reason(), Some(WaitReason::MemoryBudget));
        assert!(!small.may_start_resident());
        small.block_admission(true);
        assert_eq!(
            small.resident_wait_reason(),
            Some(WaitReason::ResourcePolicy)
        );
        Ok(())
    }
    #[test]
    fn detected_machine_limit_wins_over_defaults_and_overrides() -> Result<()> {
        let mut policy = Resources::new(
            ResourceConfiguration {
                memory_bytes: Some(8 << 30),
                ..Default::default()
            },
            8,
            Some(512 << 20),
        )?;
        assert_eq!(policy.snapshot().memory_limit_bytes, 512 << 20);
        assert!(!policy.may_start_resident());
        let a = identity(2);
        policy.pending(a.project, a.project, JobKind::Index, Instant::now())?;
        assert!(policy.next(Instant::now())?.is_none());
        Ok(())
    }
    #[test]
    fn expired_grants_and_foreign_acknowledgements_cannot_return_capacity() -> Result<()> {
        let mut policy = resources()?;
        let a = identity(2);
        let b = identity(3);
        let now = Instant::now();
        for identity in [a, b] {
            policy.resident_started(identity)?;
            policy.pending(identity.project, identity.project, JobKind::Index, now)?;
        }
        let grant = policy.next(now)?.unwrap();
        assert_eq!(grant.identity, a);
        assert!(policy.next(now + Duration::from_secs(600))?.is_none());
        assert!(policy.finished(b, grant.id).is_err());
        assert!(
            policy
                .finished(a, Incarnation::from_bytes([9; 16]))
                .is_err()
        );
        assert_eq!(policy.snapshot().running_jobs, 1);
        policy.process_exited(a)?;
        assert_eq!(policy.next(now)?.unwrap().identity, b);
        Ok(())
    }
    #[test]
    fn old_verification_cannot_starve_under_continuous_source_work() -> Result<()> {
        let mut policy = resources()?;
        let a = identity(2);
        let b = identity(3);
        let now = Instant::now();
        for identity in [a, b] {
            policy.resident_started(identity)?;
        }
        policy.pending(b.project, b.project, JobKind::Verify, now)?;
        policy.pending(a.project, a.project, JobKind::Index, now)?;
        let grant = policy.next(now)?.unwrap();
        assert_eq!(grant.identity, a);
        policy.finished(a, grant.id)?;
        policy.pending(
            a.project,
            Sha256Digest::from_bytes([9; 32]),
            JobKind::Index,
            now + Duration::from_secs(6),
        )?;
        assert_eq!(
            policy.next(now + Duration::from_secs(6))?.unwrap().identity,
            b
        );
        Ok(())
    }
    #[test]
    fn observed_pressure_and_lowered_limits_stop_new_grants_without_releasing_old() -> Result<()> {
        let mut policy = resources()?;
        let a = identity(2);
        let now = Instant::now();
        policy.resident_started(a)?;
        policy.pending(a.project, a.project, JobKind::Rebuild, now)?;
        policy.observe(Some(8 << 30), Some(2 << 30), true);
        assert!(policy.next(now)?.is_none());
        policy.observe(Some(100 << 20), Some(2 << 30), true);
        let grant = policy.next(now)?.unwrap();
        let before = policy.snapshot().memory_reserved_bytes;
        policy.reconfigure(ResourceConfiguration {
            memory_bytes: Some(1 << 30),
            ..Default::default()
        })?;
        assert_eq!(policy.snapshot().memory_reserved_bytes, before);
        assert_eq!(policy.running(a.project).unwrap().id, grant.id);
        policy.observe(None, None, false);
        assert!(!policy.snapshot().telemetry_complete);
        assert_eq!(policy.snapshot().observed_rss_bytes, None);
        Ok(())
    }
    #[test]
    fn one_project_can_use_bounded_parallel_extraction_and_residents_exceed_four() -> Result<()> {
        let mut policy = Resources::new(
            ResourceConfiguration {
                preset: ResourcePreset::Throughput,
                ..Default::default()
            },
            32,
            Some(32 << 30),
        )?;
        for n in 2..10 {
            policy.resident_started(identity(n))?;
        }
        assert_eq!(policy.snapshot().resident_workers, 8);
        let now = Instant::now();
        let a = identity(2);
        policy.pending(a.project, a.project, JobKind::Index, now)?;
        assert_eq!(policy.next(now)?.unwrap().extraction_threads, 4);
        Ok(())
    }
    #[test]
    fn optional_reservation_capacity_is_literal_sixteen_and_refuses_seventeen_without_eviction()
    -> Result<()> {
        let resources = Resources::new(ResourceConfiguration::default(), 32, Some(128 << 30))?;
        let before = resources.reserved();
        let mut actual = Vec::new();
        for id in 1..=16 {
            actual.push(resources.reserve_optional(
                Incarnation::from_bytes([id; 16]),
                1 << 20,
                Some(64 << 30),
            )?);
        }
        assert_eq!(MAX_OPTIONAL_RESERVATIONS, 16);
        assert_eq!(resources.reserved(), before + (16 << 20));
        assert!(
            resources
                .reserve_optional(Incarnation::from_bytes([17; 16]), 1 << 20, Some(64 << 30))
                .is_err()
        );
        assert_eq!(resources.reserved(), before + (16 << 20));
        drop(actual);
        assert_eq!(resources.reserved(), before);
        Ok(())
    }
}

#[cfg(test)]
mod warm_phase_tests {
    use super::{tests::identity, *};
    #[test]
    fn measured_extra_reuses_full_peak_without_requiring_resident_bytes_again() -> Result<()> {
        let resources = Resources::new(ResourceConfiguration::default(), 32, Some(128 << 30))?;
        let before = resources.reserved();
        let resident = resources.reserve_optional(
            Incarnation::from_bytes([81; 16]),
            16 << 30,
            Some(40 << 30),
        )?;
        assert_eq!(resources.reserved(), before + (16 << 30));
        assert!(resources.reuse_optional(&resident, Some(3 << 30)).is_err());
        let reuse = resources.reuse_optional_with_extra(&resident, 2 << 30, Some(3 << 30))?;
        assert_eq!(reuse.warm_extra_bytes(), 2 << 30);
        reuse.validate(&resident)?;
        assert_eq!(resources.reserved(), before + (16 << 30));
        assert!(
            resources
                .reuse_optional_with_extra(&resident, 2 << 30, Some(2 << 30))
                .is_err()
        );
        assert!(
            resources
                .reuse_optional_with_extra(&resident, 17 << 30, Some(40 << 30))
                .is_err()
        );
        assert!(
            resources
                .reuse_optional_with_extra(&resident, 0, None)
                .is_err()
        );
        drop(resident);
        assert_eq!(resources.reserved(), before);
        Ok(())
    }
    #[test]
    fn measured_extra_still_refuses_foreign_charge_pressure_and_stale_epoch() -> Result<()> {
        let mut resources = Resources::new(ResourceConfiguration::default(), 32, Some(128 << 30))?;
        let foreign = Resources::new(ResourceConfiguration::default(), 32, Some(128 << 30))?;
        let resident = resources.reserve_optional(
            Incarnation::from_bytes([82; 16]),
            16 << 30,
            Some(40 << 30),
        )?;
        assert!(
            foreign
                .reuse_optional_with_extra(&resident, 1, Some(40 << 30))
                .is_err()
        );
        let reuse = resources.reuse_optional_with_extra(&resident, 1, Some(1 << 30))?;
        resources.reconfigure(ResourceConfiguration {
            memory_bytes: Some(8 << 30),
            ..Default::default()
        })?;
        assert!(reuse.validate(&resident).is_err());
        assert!(
            resources
                .reuse_optional_with_extra(&resident, 1, Some(40 << 30))
                .is_err()
        );
        Ok(())
    }
    /// Hand-worked cases for eight processors: limit = memory / 4 (2–32 GiB)
    /// Balanced, / 8 (2–8 GiB) Responsive, / 2 (2–64 GiB) Throughput, or the
    /// override. Service reserves 32 MiB plus memory / 64 (128–768 MiB).
    /// The model reserves 384 MiB plus 96 MiB per additional thread. After
    /// accounting for a 768 MiB job, each 512 MiB fits one query reserve, with
    /// a range of 1–32 reserves. The reported resident limit applies the
    /// preset cap and the two-slot minimum. Query headroom uses up to four
    /// reserves, without either resident-slot adjustment.
    #[test]
    fn resident_caps_matrix_lowers_only_new_residents() -> Result<()> {
        let gib = 1u64 << 30;
        let mib = 1u64 << 20;
        let balanced = || ResourceConfiguration::default();
        let responsive = || ResourceConfiguration {
            preset: ResourcePreset::Responsive,
            ..Default::default()
        };
        let throughput = || ResourceConfiguration {
            preset: ResourcePreset::Throughput,
            ..Default::default()
        };
        let overridden = || ResourceConfiguration {
            memory_bytes: Some(8 * gib),
            ..Default::default()
        };
        // (configuration, memory GiB, computed residents, reported limit)
        let cases: [(ResourceConfiguration, u64, u64, usize); 20] = [
            (balanced(), 8, 1, 2),
            (balanced(), 16, 5, 2),
            (balanced(), 32, 12, 4),
            (balanced(), 64, 28, 8),
            (balanced(), 128, 32, 8),
            (responsive(), 8, 1, 2),
            (responsive(), 16, 1, 2),
            (responsive(), 32, 4, 4),
            (responsive(), 64, 12, 8),
            (responsive(), 128, 12, 8),
            (throughput(), 8, 4, 2),
            (throughput(), 16, 12, 4),
            (throughput(), 32, 28, 8),
            (throughput(), 64, 32, 16),
            (throughput(), 128, 32, 16),
            // An 8 GiB override is uncapped.
            (overridden(), 8, 13, 13),
            (overridden(), 16, 13, 13),
            (overridden(), 32, 12, 12),
            (overridden(), 64, 12, 12),
            (overridden(), 128, 12, 12),
        ];
        for (configuration, memory, computed, reported) in cases {
            let label = format!("{:?} {memory} GiB", configuration.preset);
            let snapshot = Resources::new(configuration, 8, Some(memory * gib))?.snapshot();
            assert_eq!(snapshot.resident_limit, reported, "{label}");
            assert_eq!(
                snapshot.query_headroom_bytes,
                computed.min(4) * 512 * mib,
                "{label}"
            );
        }
        Ok(())
    }
    /// Each memory-class threshold applies at the first byte of that class.
    /// Responsive at 15 GiB budgets one query reserve and exposes two slots.
    #[test]
    fn resident_cap_threshold_edges() -> Result<()> {
        let gib = 1u64 << 30;
        let preset = |preset| ResourceConfiguration {
            preset,
            ..Default::default()
        };
        use ResourcePreset::{Balanced, Responsive, Throughput};
        // (preset, threshold GiB, reported below, reported at and above)
        let cases = [
            (Balanced, 15, 2, 2),
            (Balanced, 30, 2, 4),
            (Balanced, 60, 4, 8),
            (Responsive, 15, 2, 2),
            (Responsive, 30, 2, 4),
            (Responsive, 60, 4, 8),
            (Throughput, 15, 2, 4),
            (Throughput, 30, 4, 8),
            (Throughput, 60, 8, 16),
        ];
        for (chosen, threshold, below, at) in cases {
            let limit = |memory| -> Result<usize> {
                Ok(Resources::new(preset(chosen), 8, Some(memory))?
                    .snapshot()
                    .resident_limit)
            };
            let edge = threshold * gib;
            assert_eq!(limit(edge - 1)?, below, "{chosen:?} {threshold} - 1");
            assert_eq!(limit(edge)?, at, "{chosen:?} {threshold}");
            assert_eq!(limit(edge + 1)?, at, "{chosen:?} {threshold} + 1");
        }
        Ok(())
    }
    /// 16 GiB Balanced computes five residents and is capped at two. Job
    /// admission still keeps headroom for four: with one resident the
    /// reservation is 288 + 480 + 512 = 1,280 MiB and query headroom
    /// 3 x 512 MiB. A second extraction thread (768 + 580 MiB) would need
    /// 4,164 MiB of the 4,096 MiB limit, so the job gets one thread and
    /// 768 MiB, as before the cap. At the cap, two slots of headroom remain.
    #[test]
    fn capped_16_gib_keeps_uncapped_query_headroom_and_job_admission() -> Result<()> {
        let mib = 1u64 << 20;
        let mut policy = Resources::new(ResourceConfiguration::default(), 8, Some(16 << 30))?;
        let now = Instant::now();
        policy.resident_started(identity(2))?;
        assert_eq!(policy.snapshot().query_headroom_bytes, 1536 * mib);
        policy.pending(
            identity(2).project,
            identity(2).project,
            JobKind::Index,
            now,
        )?;
        let grant = policy.next(now)?.unwrap();
        assert_eq!(grant.extraction_threads, 1);
        assert_eq!(grant.working_memory_bytes, 768 * mib);
        policy.resident_started(identity(3))?;
        assert_eq!(policy.snapshot().query_headroom_bytes, 1024 * mib);
        assert_eq!(policy.snapshot().resident_limit, 2);
        Ok(())
    }
    /// 16 GiB, Balanced: the third project waits for the cap, not for memory,
    /// and a running job does not change that.
    #[test]
    fn capped_16_gib_refuses_the_third_project_with_resident_capacity() -> Result<()> {
        let mut policy = Resources::new(ResourceConfiguration::default(), 8, Some(16 << 30))?;
        let now = Instant::now();
        policy.resident_started(identity(2))?;
        policy.pending(
            identity(2).project,
            identity(2).project,
            JobKind::Index,
            now,
        )?;
        assert!(policy.next(now)?.is_some());
        policy.resident_started(identity(3))?;
        assert_eq!(
            policy.resident_wait_reason(),
            Some(WaitReason::ResidentCapacity)
        );
        assert!(policy.resident_started(identity(4)).is_err());
        Ok(())
    }
}

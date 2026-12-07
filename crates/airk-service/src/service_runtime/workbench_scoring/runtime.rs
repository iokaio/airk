// SPDX-License-Identifier: Apache-2.0
//! One resident gte session and one bounded waiting attempt.

use super::model::{self, Bundle, Resident};
use airk_core::{
    agent_assist::settings::SettingsApply,
    service::ControlResponse,
    workbench_scoring::{
        GTE_COLD_MS, GTE_GPU_COLD_MS, GTE_WARM_MS, GteRoute, ReadRefusal, ScoringUse,
    },
};
use airk_mcp::read_attempt::ReadAttemptContext;
use ort::session::RunOptions;
use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

pub(in crate::service_runtime) struct Owner<T = Resident> {
    lane: Arc<Semaphore>,
    admission: Arc<Semaphore>,
    custody: Arc<Mutex<Custody<T>>>,
    closing: CancellationToken,
}

impl<T> Default for Owner<T> {
    fn default() -> Self {
        Self {
            lane: Arc::new(Semaphore::new(1)),
            admission: Arc::new(Semaphore::new(2)),
            custody: Arc::default(),
            closing: CancellationToken::new(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Observation {
    pub(super) active_route: Option<GteRoute>,
    pub(super) verified: bool,
    pub(super) model_refusal: Option<ReadRefusal>,
    pub(super) gpu_refusal: Option<ReadRefusal>,
    /// A background GPU admission and warm-up is in progress; CPU carries scoring.
    pub(super) gpu_warming: bool,
}

struct Custody<T> {
    ticket: CancellationToken,
    idle: Option<(GteRoute, T)>,
    observation: Observation,
}

impl<T> Default for Custody<T> {
    fn default() -> Self {
        Self {
            ticket: CancellationToken::new(),
            idle: None,
            observation: Observation::default(),
        }
    }
}

impl<T> Custody<T> {
    fn revoke(&mut self) -> Option<(GteRoute, T)> {
        self.ticket.cancel();
        self.observation.active_route = None;
        self.observation.gpu_refusal = None;
        self.observation.gpu_warming = false;
        self.idle.take()
    }

    fn enable(&mut self) {
        if self.ticket.is_cancelled() {
            self.ticket = CancellationToken::new();
        }
    }

    fn park(
        &mut self,
        ticket: &CancellationToken,
        model: &mut Option<(GteRoute, T)>,
    ) -> Result<(), ReadRefusal> {
        if ticket.is_cancelled() {
            return Err(ReadRefusal::ConfigurationChanged);
        }
        self.observation.active_route = model.as_ref().map(|(route, _)| *route);
        self.idle = model.take();
        Ok(())
    }
}

struct StopOnDrop(Arc<RunOptions>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let _ = self.0.terminate();
    }
}

pub(super) struct Job {
    pub owner: Weak<super::super::State>,
    pub started: Instant,
    pub route: GteRoute,
    pub purpose: ScoringUse,
    pub expected_revision: String,
    pub ticket: CancellationToken,
    pub query: String,
    pub inputs: Vec<String>,
}

pub(super) trait ScoreJob<T>: Send + 'static {
    fn admission(&self) -> (Instant, GteRoute, CancellationToken);
    fn settings_current(&self) -> bool;
    fn check_live(&self, context: &ReadAttemptContext) -> Result<(), ReadRefusal>;
    fn attempt(
        &self,
        route: GteRoute,
        model: &mut Option<(GteRoute, T)>,
        options: &RunOptions,
        context: &ReadAttemptContext,
        deadline: Instant,
        verified: &mut bool,
    ) -> Result<Score, ReadRefusal>;
}

impl Job {
    fn open(
        &self,
        route: GteRoute,
        options: &RunOptions,
        deadline: Instant,
        verified: &mut bool,
    ) -> Result<Resident, ReadRefusal> {
        let state = self
            .owner
            .upgrade()
            .ok_or(ReadRefusal::ConfigurationChanged)?;
        if let ControlResponse::Resources { observation, .. } = state.supervisor.resource_status()
            && observation
                .configuration
                .memory_bytes
                .is_some_and(|bytes| bytes < (1536 << 20))
        {
            return Err(ReadRefusal::InsufficientHostMemory);
        }
        let bundle = Bundle::load(&model::executable()?, route, deadline)?;
        *verified = true;
        if Instant::now() >= deadline {
            return Err(ReadRefusal::TimedOut);
        }
        #[cfg(feature = "gte-cuda")]
        let lease = (route == GteRoute::Cuda).then(|| state.scoring_lease.clone());
        #[cfg(not(feature = "gte-cuda"))]
        let lease = None;
        Resident::open(bundle, route, lease, options, deadline)
    }
}

impl ScoreJob<Resident> for Job {
    fn admission(&self) -> (Instant, GteRoute, CancellationToken) {
        (self.started, self.route, self.ticket.clone())
    }

    fn settings_current(&self) -> bool {
        !self.ticket.is_cancelled() && super::settings_match(&self.expected_revision, self.purpose)
    }

    fn check_live(&self, context: &ReadAttemptContext) -> Result<(), ReadRefusal> {
        if !self.settings_current() {
            return Err(ReadRefusal::ConfigurationChanged);
        }
        context.check_delivery_live().map_err(|error| {
            if error.kind() == std::io::ErrorKind::TimedOut {
                ReadRefusal::TimedOut
            } else {
                ReadRefusal::ConfigurationChanged
            }
        })
    }

    fn attempt(
        &self,
        route: GteRoute,
        model: &mut Option<(GteRoute, Resident)>,
        options: &RunOptions,
        context: &ReadAttemptContext,
        deadline: Instant,
        verified: &mut bool,
    ) -> Result<Score, ReadRefusal> {
        self.check_live(context)?;
        if model.as_ref().is_none_or(|(current, _)| *current != route) {
            drop(model.take());
            let resident = self.open(route, options, deadline, verified)?;
            *model = Some((route, resident));
        }
        self.check_live(context)?;
        if Instant::now() >= deadline {
            return Err(ReadRefusal::TimedOut);
        }
        let (_, resident) = model.as_mut().ok_or(ReadRefusal::Runtime)?;
        let inputs = &self.inputs[..self.inputs.len().min(route.max_pairs())];
        let logits = resident.score(&self.query, inputs, options, deadline)?;
        Ok(Score { route, logits })
    }
}

pub(in crate::service_runtime) fn resource_policy(
    state: &super::super::State,
) -> (bool, Option<u64>) {
    if let ControlResponse::Resources { observation, .. } = state.supervisor.resource_status() {
        (
            observation.configuration.allow_gpu,
            observation.configuration.memory_bytes,
        )
    } else {
        (false, None)
    }
}

/// The GPU route is on by default; the owner's `workbench.scoring.gpu`
/// setting turns it off, and Core ML also needs macOS 15. A recorded refusal
/// keeps the CPU route until the next settings change revokes the session.
pub(super) fn preferred_route(state: &super::super::State) -> GteRoute {
    if state.scoring_runtime.observe().gpu_refusal.is_none()
        && let Some(route) = super::admitted_gpu_route()
    {
        return route;
    }
    GteRoute::Cpu
}

pub(in crate::service_runtime) fn prewarm(state: &Arc<super::super::State>) {
    let Some(store) = airk_core::agent_assist::settings::store() else {
        return;
    };
    let settings = store.document("");
    let purpose = if super::enabled(&settings, ScoringUse::Search.key()) {
        ScoringUse::Search
    } else if super::enabled(&settings, ScoringUse::ScreenContext.key()) {
        ScoringUse::ScreenContext
    } else {
        return;
    };
    if !model::executable().is_ok_and(|image| model::model_dir(&image).is_ok()) {
        return;
    }
    let started = Instant::now();
    let gpu = preferred_route(state);
    let job = |route| Job {
        owner: Arc::downgrade(state),
        started,
        route,
        purpose,
        expected_revision: settings.revision.clone(),
        ticket: state.scoring_runtime.ticket(),
        query: "Local ranking".into(),
        inputs: vec!["Rank passages on this device.".into()],
    };
    let cpu = job(GteRoute::Cpu);
    let warming = Arc::clone(state);
    tokio::spawn(async move {
        let context = ReadAttemptContext::new(
            started + Duration::from_millis(GTE_COLD_MS),
            CancellationToken::new(),
        );
        let _ = warming.scoring_runtime.score(cpu, &context).await;
    });
    if gpu != GteRoute::Cpu {
        // The GPU route warms off the request path with its own budget.
        let job = job(gpu);
        let state = Arc::clone(state);
        tokio::spawn(async move {
            let _ = state.scoring_runtime.warm_gpu(job, gpu, Instant::now).await;
        });
    }
}

pub(super) struct Score {
    pub(super) route: GteRoute,
    pub(super) logits: Vec<f32>,
}

impl<T: Send + 'static> Owner<T> {
    fn custody(&self) -> std::sync::MutexGuard<'_, Custody<T>> {
        self.custody
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn observe(&self) -> Observation {
        self.custody().observation
    }

    pub(super) fn busy(&self) -> bool {
        self.admission.available_permits() < 2
    }

    pub(in crate::service_runtime) fn apply_settings(
        &self,
        request: &SettingsApply,
    ) -> ControlResponse {
        let response = super::super::agent_hooks::settings_apply(request, true);
        if let ControlResponse::AgentSettings { document } = &response {
            let mut custody = self.custody();
            let retired = custody.revoke();
            // A settings change retries an admitted GPU route and its cleanup.
            super::coreml_cache::clear_cleanup_failure();
            if super::scoring_requested(document) {
                custody.enable();
            }
            drop(custody);
            drop(retired);
        }
        response
    }

    pub(super) fn ticket(&self) -> CancellationToken {
        self.custody().ticket.clone()
    }

    pub(in crate::service_runtime) fn revoke(&self) {
        let retired = self.custody().revoke();
        drop(retired);
    }

    pub(in crate::service_runtime) fn reset_resources(&self) {
        let mut custody = self.custody();
        let retired = custody.revoke();
        custody.enable();
        drop(custody);
        drop(retired);
    }

    pub(in crate::service_runtime) async fn close(&self) {
        self.closing.cancel();
        if let Ok(_permit) = self.lane.acquire().await {
            self.revoke();
        }
    }

    /// Admit and warm the GPU route off the request path with the
    /// `GTE_GPU_COLD_MS` budget measured on `now`. A deadline hit retries once;
    /// any other refusal, or a second deadline hit, is recorded so status
    /// reports it and requests keep CPU. Success parks the GPU session as the
    /// resident model and retires the CPU one.
    pub(super) async fn warm_gpu(
        &self,
        job: impl ScoreJob<T>,
        route: GteRoute,
        now: impl Fn() -> Instant + Send + 'static,
    ) -> Result<GteRoute, ReadRefusal> {
        let (_, _, ticket) = job.admission();
        {
            let mut custody = self.custody();
            let resident = custody
                .idle
                .as_ref()
                .is_some_and(|(current, _)| *current == route);
            if route == GteRoute::Cpu
                || ticket.is_cancelled()
                || resident
                || custody.observation.gpu_warming
                || custody.observation.gpu_refusal.is_some()
            {
                return Err(ReadRefusal::Busy);
            }
            custody.observation.gpu_warming = true;
        }
        let worker_ticket = ticket.clone();
        let opened = tokio::task::spawn_blocking(move || {
            let mut verified = false;
            for retry in [false, true] {
                let deadline = now() + Duration::from_millis(GTE_GPU_COLD_MS);
                let context = ReadAttemptContext::new(deadline, CancellationToken::new());
                let options = RunOptions::new().map_err(|_| ReadRefusal::Runtime)?;
                let mut model = None;
                match job.attempt(
                    route,
                    &mut model,
                    &options,
                    &context,
                    deadline,
                    &mut verified,
                ) {
                    Ok(_) => return Ok((model, verified)),
                    Err(ReadRefusal::TimedOut) if !retry && !worker_ticket.is_cancelled() => {}
                    Err(reason) => return Err(reason),
                }
            }
            Err(ReadRefusal::TimedOut)
        })
        .await
        .unwrap_or(Err(ReadRefusal::Runtime));
        let (mut model, verified) = match opened {
            Ok(opened) => opened,
            Err(reason) => {
                let mut custody = self.custody();
                if !ticket.is_cancelled() {
                    custody.observation.gpu_warming = false;
                    if reason != ReadRefusal::ConfigurationChanged {
                        custody.observation.gpu_refusal = Some(reason);
                    }
                }
                return Err(reason);
            }
        };
        let lane = tokio::select! {
            biased;
            () = self.closing.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = ticket.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            permit = self.lane.clone().acquire_owned() => permit.map_err(|_| ReadRefusal::Busy)?,
        };
        let retired = {
            let mut custody = self.custody();
            if ticket.is_cancelled() {
                return Err(ReadRefusal::ConfigurationChanged);
            }
            custody.observation.gpu_warming = false;
            if verified {
                custody.observation.verified = true;
                custody.observation.model_refusal = None;
            }
            let retired = custody.idle.take();
            custody.park(&ticket, &mut model)?;
            retired
        };
        drop(retired);
        drop(lane);
        Ok(route)
    }

    pub(super) async fn score(
        &self,
        job: impl ScoreJob<T>,
        context: &ReadAttemptContext,
    ) -> Result<Score, ReadRefusal> {
        let admitted = self
            .admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| ReadRefusal::Busy)?;
        let (started, requested, ticket) = job.admission();
        let warm_deadline = context
            .deadline()
            .min(started + Duration::from_millis(GTE_WARM_MS));
        let lane = tokio::select! {
            biased;
            () = self.closing.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = ticket.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = context.cancellation().cancelled() => return Err(ReadRefusal::TimedOut),
            () = tokio::time::sleep_until(warm_deadline.into()) => return Err(ReadRefusal::Busy),
            permit = self.lane.clone().acquire_owned() => permit.map_err(|_| ReadRefusal::Busy)?,
        };
        job.check_live(context)?;
        let (preferred, mut model) = {
            let mut state = self.custody();
            // Requests never cold-open the GPU route. They use it once the
            // background warm-up has made it resident, and CPU until then.
            let gpu_resident = state
                .idle
                .as_ref()
                .is_some_and(|(route, _)| *route == requested);
            let preferred = if state.observation.gpu_refusal.is_some() || !gpu_resident {
                GteRoute::Cpu
            } else {
                requested
            };
            if state.observation.active_route != Some(preferred) {
                state.observation.active_route = None;
            }
            (preferred, state.idle.take())
        };
        let warm = model.as_ref().is_some_and(|(route, _)| *route == preferred);
        let deadline = if warm {
            warm_deadline
        } else {
            context
                .deadline()
                .min(started + Duration::from_millis(GTE_COLD_MS))
        };
        let options = Arc::new(RunOptions::new().map_err(|_| ReadRefusal::Runtime)?);
        let _stop = StopOnDrop(options.clone());
        let custody = self.custody.clone();
        let native_context = context.clone();
        let worker_ticket = ticket.clone();
        let mut task = tokio::task::spawn_blocking(move || {
            let _lane = lane;
            let _admitted = admitted;
            let mut verified = model.is_some();
            let output = job.attempt(
                preferred,
                &mut model,
                &options,
                &native_context,
                deadline,
                &mut verified,
            );
            let output = match output {
                Err(
                    reason @ (ReadRefusal::ProviderUnavailable
                    | ReadRefusal::ProviderPlacement
                    | ReadRefusal::UntrustedLibraryLocation
                    | ReadRefusal::PrerequisiteMissing
                    | ReadRefusal::PrerequisiteMismatch
                    | ReadRefusal::DriverMismatch
                    // A lazy Core ML bucket refused by scoring-local memory admission.
                    | ReadRefusal::InsufficientHostMemory
                    | ReadRefusal::InsufficientDiscreteMemory
                    | ReadRefusal::InsufficientSharedMemory
                    | ReadRefusal::SharedBudgetUnavailable
                    | ReadRefusal::Runtime),
                ) if preferred != GteRoute::Cpu => {
                    {
                        let mut custody = custody.lock().map_err(|_| ReadRefusal::Runtime)?;
                        if worker_ticket.is_cancelled() {
                            return Err(ReadRefusal::ConfigurationChanged);
                        }
                        custody.observation.active_route = None;
                        custody.observation.gpu_refusal = Some(reason);
                    }
                    drop(model.take());
                    job.attempt(
                        GteRoute::Cpu,
                        &mut model,
                        &options,
                        &native_context,
                        deadline,
                        &mut verified,
                    )
                }
                output => output,
            };

            if !job.settings_current() {
                return Err(ReadRefusal::ConfigurationChanged);
            }
            let mut custody = custody.lock().map_err(|_| ReadRefusal::Runtime)?;
            if worker_ticket.is_cancelled() {
                return Err(ReadRefusal::ConfigurationChanged);
            }
            if verified {
                custody.observation.verified = true;
                custody.observation.model_refusal = None;
            }
            if let Err(reason @ (ReadRefusal::ModelAbsent | ReadRefusal::Integrity)) = output {
                custody.observation.verified = false;
                custody.observation.model_refusal = Some(reason);
                drop(model.take());
            } else if matches!(output, Err(ReadRefusal::Runtime)) && Instant::now() < deadline {
                drop(model.take());
            }
            custody.park(&worker_ticket, &mut model)?;
            output.and_then(|score| {
                job.check_live(&native_context)?;
                Ok(score)
            })
        });
        tokio::select! {
            biased;
            () = self.closing.cancelled() => Err(ReadRefusal::ConfigurationChanged),
            () = ticket.cancelled() => Err(ReadRefusal::ConfigurationChanged),
            () = context.cancellation().cancelled() => Err(ReadRefusal::TimedOut),
            () = tokio::time::sleep_until(deadline.into()) => Err(ReadRefusal::TimedOut),
            result = &mut task => result.map_err(|_| ReadRefusal::Runtime)?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    type CudaOpen = Box<dyn Fn(Instant) -> Result<(), ReadRefusal> + Send + Sync>;

    /// GPU opens run `cuda` with the attempt's deadline; CPU opens succeed at once.
    struct WarmJob {
        ticket: CancellationToken,
        cuda: CudaOpen,
        attempts: Arc<AtomicUsize>,
        deadlines: Arc<Mutex<Vec<Instant>>>,
    }

    impl ScoreJob<()> for WarmJob {
        fn admission(&self) -> (Instant, GteRoute, CancellationToken) {
            (Instant::now(), GteRoute::Cuda, self.ticket.clone())
        }

        fn settings_current(&self) -> bool {
            !self.ticket.is_cancelled()
        }

        fn check_live(&self, _context: &ReadAttemptContext) -> Result<(), ReadRefusal> {
            self.settings_current()
                .then_some(())
                .ok_or(ReadRefusal::ConfigurationChanged)
        }

        fn attempt(
            &self,
            route: GteRoute,
            model: &mut Option<(GteRoute, ())>,
            _options: &RunOptions,
            _context: &ReadAttemptContext,
            deadline: Instant,
            verified: &mut bool,
        ) -> Result<Score, ReadRefusal> {
            if model.as_ref().is_none_or(|(current, _)| *current != route) {
                if route == GteRoute::Cuda {
                    self.attempts.fetch_add(1, Ordering::SeqCst);
                    self.deadlines.lock().unwrap().push(deadline);
                    (self.cuda)(deadline)?;
                }
                *model = Some((route, ()));
                *verified = true;
            }
            Ok(Score {
                route,
                logits: vec![0.5],
            })
        }
    }

    fn warm_job(
        scorer: &Owner<()>,
        cuda: CudaOpen,
    ) -> (WarmJob, Arc<AtomicUsize>, Arc<Mutex<Vec<Instant>>>) {
        let attempts = Arc::new(AtomicUsize::new(0));
        let deadlines = Arc::new(Mutex::new(Vec::new()));
        let job = WarmJob {
            ticket: scorer.ticket(),
            cuda,
            attempts: attempts.clone(),
            deadlines: deadlines.clone(),
        };
        (job, attempts, deadlines)
    }

    fn request(scorer: &Owner<()>) -> (WarmJob, ReadAttemptContext) {
        let (job, _, _) = warm_job(scorer, Box::new(|_| Ok(())));
        let context = ReadAttemptContext::new(
            Instant::now() + Duration::from_millis(GTE_COLD_MS),
            CancellationToken::new(),
        );
        (job, context)
    }

    #[tokio::test]
    async fn requests_score_on_cpu_while_the_gpu_warms_off_the_request_path() {
        let scorer = Arc::new(Owner::<()>::default());
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Mutex::new(release_rx);
        let (job, attempts, _) = warm_job(
            &scorer,
            Box::new(move |_| {
                entered_tx.send(()).unwrap();
                release_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap();
                Ok(())
            }),
        );
        let warming = scorer.clone();
        let warm =
            tokio::spawn(async move { warming.warm_gpu(job, GteRoute::Cuda, Instant::now).await });
        tokio::task::spawn_blocking(move || entered_rx.recv_timeout(Duration::from_secs(10)))
            .await
            .unwrap()
            .expect("GPU warm-up never started");
        assert!(scorer.observe().gpu_warming);
        // A request that prefers CUDA is served on CPU while the GPU warms.
        let (cpu_request, context) = request(&scorer);
        let served = scorer.score(cpu_request, &context).await.unwrap();
        assert_eq!(served.route, GteRoute::Cpu);
        assert_eq!(scorer.observe().active_route, Some(GteRoute::Cpu));
        release_tx.send(()).unwrap();
        assert_eq!(warm.await.unwrap(), Ok(GteRoute::Cuda));
        let settled = scorer.observe();
        assert_eq!(settled.active_route, Some(GteRoute::Cuda));
        assert!(!settled.gpu_warming);
        assert_eq!(settled.gpu_refusal, None);
        // The resident GPU session now carries requests without reopening.
        let (gpu_request, context) = request(&scorer);
        assert_eq!(
            scorer.score(gpu_request, &context).await.unwrap().route,
            GteRoute::Cuda
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_gpu_deadline_retries_once_on_the_injected_clock_then_records_the_refusal() {
        let scorer = Owner::<()>::default();
        let origin = Instant::now();
        let ticks = Arc::new(AtomicUsize::new(0));
        let clock = {
            let ticks = ticks.clone();
            move || origin + Duration::from_secs(40) * ticks.fetch_add(1, Ordering::SeqCst) as u32
        };
        let (job, attempts, deadlines) =
            warm_job(&scorer, Box::new(|_| Err(ReadRefusal::TimedOut)));
        assert_eq!(
            scorer.warm_gpu(job, GteRoute::Cuda, clock).await,
            Err(ReadRefusal::TimedOut)
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        let budget = Duration::from_millis(30_000);
        assert_eq!(
            *deadlines.lock().unwrap(),
            vec![origin + budget, origin + Duration::from_secs(40) + budget]
        );
        let settled = scorer.observe();
        assert_eq!(settled.gpu_refusal, Some(ReadRefusal::TimedOut));
        assert!(!settled.gpu_warming);
        // A recorded refusal keeps later warm-ups from starting until settings change.
        let (again, attempts, _) = warm_job(&scorer, Box::new(|_| Ok(())));
        assert_eq!(
            scorer.warm_gpu(again, GteRoute::Cuda, Instant::now).await,
            Err(ReadRefusal::Busy)
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_missing_prerequisite_is_recorded_without_a_retry() {
        let scorer = Owner::<()>::default();
        let (job, attempts, _) =
            warm_job(&scorer, Box::new(|_| Err(ReadRefusal::PrerequisiteMissing)));
        assert_eq!(
            scorer.warm_gpu(job, GteRoute::Cuda, Instant::now).await,
            Err(ReadRefusal::PrerequisiteMissing)
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        assert_eq!(
            scorer.observe().gpu_refusal,
            Some(ReadRefusal::PrerequisiteMissing)
        );
    }

    #[tokio::test]
    async fn a_settings_change_during_the_warm_up_discards_it_without_a_refusal() {
        let scorer = Arc::new(Owner::<()>::default());
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Mutex::new(release_rx);
        let (job, _, _) = warm_job(
            &scorer,
            Box::new(move |_| {
                entered_tx.send(()).unwrap();
                release_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap();
                Ok(())
            }),
        );
        let warming = scorer.clone();
        let warm =
            tokio::spawn(async move { warming.warm_gpu(job, GteRoute::Cuda, Instant::now).await });
        tokio::task::spawn_blocking(move || entered_rx.recv_timeout(Duration::from_secs(10)))
            .await
            .unwrap()
            .expect("GPU warm-up never started");
        scorer.revoke();
        release_tx.send(()).unwrap();
        assert_eq!(warm.await.unwrap(), Err(ReadRefusal::ConfigurationChanged));
        let settled = scorer.observe();
        assert_eq!(settled.active_route, None);
        assert_eq!(settled.gpu_refusal, None);
        assert!(!settled.gpu_warming);
    }

    struct FallbackJob {
        ticket: CancellationToken,
        started: Instant,
        refusal: ReadRefusal,
        cpu_started: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
        release_cpu: std::sync::mpsc::Receiver<()>,
    }

    impl ScoreJob<()> for FallbackJob {
        fn admission(&self) -> (Instant, GteRoute, CancellationToken) {
            (self.started, GteRoute::Cuda, self.ticket.clone())
        }

        fn settings_current(&self) -> bool {
            !self.ticket.is_cancelled()
        }

        fn check_live(&self, _context: &ReadAttemptContext) -> Result<(), ReadRefusal> {
            self.settings_current()
                .then_some(())
                .ok_or(ReadRefusal::ConfigurationChanged)
        }

        fn attempt(
            &self,
            route: GteRoute,
            model: &mut Option<(GteRoute, ())>,
            _options: &RunOptions,
            _context: &ReadAttemptContext,
            deadline: Instant,
            verified: &mut bool,
        ) -> Result<Score, ReadRefusal> {
            if route == GteRoute::Cuda {
                assert_eq!(*model, Some((GteRoute::Cuda, ())));
                return Err(self.refusal);
            }
            assert_eq!(route, GteRoute::Cpu);
            assert!(model.is_none());
            self.cpu_started
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(())
                .unwrap();
            self.release_cpu
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            *model = Some((route, ()));
            *verified = true;
            Ok(Score {
                route,
                logits: vec![0.25],
            })
        }
    }

    #[tokio::test]
    async fn gpu_refusal_is_observable_before_the_cpu_attempt_settles() {
        for refusal in [
            ReadRefusal::ProviderUnavailable,
            ReadRefusal::ProviderPlacement,
            ReadRefusal::UntrustedLibraryLocation,
            ReadRefusal::PrerequisiteMissing,
            ReadRefusal::PrerequisiteMismatch,
            ReadRefusal::DriverMismatch,
            ReadRefusal::InsufficientDiscreteMemory,
            ReadRefusal::Runtime,
        ] {
            let scorer = Arc::new(Owner::<()>::default());
            let ticket = scorer.ticket();
            let mut resident = Some((GteRoute::Cuda, ()));
            scorer.custody().park(&ticket, &mut resident).unwrap();
            assert_eq!(scorer.observe().active_route, Some(GteRoute::Cuda));
            let started = Instant::now();
            let (enter, entered) = tokio::sync::oneshot::channel();
            let (release, release_cpu) = std::sync::mpsc::channel();
            let job = FallbackJob {
                ticket,
                started,
                refusal,
                cpu_started: Mutex::new(Some(enter)),
                release_cpu,
            };
            let context = ReadAttemptContext::new(
                started + Duration::from_millis(GTE_COLD_MS),
                CancellationToken::new(),
            );
            let running = scorer.clone();
            let task = tokio::spawn(async move { running.score(job, &context).await });
            tokio::time::timeout(Duration::from_millis(GTE_WARM_MS), entered)
                .await
                .expect("CPU fallback never entered")
                .expect("CPU fallback closed before observation");
            let during = scorer.observe();
            assert_eq!(during.active_route, None);
            assert_eq!(during.gpu_refusal, Some(refusal));
            release.send(()).unwrap();
            let result = task.await.unwrap().unwrap();
            assert_eq!(result.route, GteRoute::Cpu);
            assert_eq!(result.logits, [0.25]);
            let settled = scorer.observe();
            assert_eq!(settled.active_route, Some(GteRoute::Cpu));
            assert_eq!(settled.gpu_refusal, Some(refusal));
        }
    }

    struct Model(Arc<AtomicBool>);

    impl Drop for Model {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn revocation_cancels_the_active_ticket_and_retires_the_model_when_the_run_settles() {
        let mut custody = Custody::default();
        let dropped = Arc::new(AtomicBool::new(false));
        let ticket = custody.ticket.clone();
        let mut model = Some((GteRoute::Cpu, Model(dropped.clone())));
        custody.park(&ticket, &mut model).unwrap();

        // The blocking worker takes custody before its native call. Revocation
        // must complete without touching that worker's borrowed session.
        let mut in_flight = custody.idle.take();
        assert!(custody.revoke().is_none());
        tokio::time::timeout(Duration::from_secs(1), ticket.cancelled())
            .await
            .expect("revocation must release the in-flight read");
        assert!(!dropped.load(Ordering::SeqCst));

        // A user's immediate re-enable gets a fresh ticket. An old run may
        // reach its final handoff at any point after that re-enable.
        custody.enable();
        assert!(!custody.ticket.is_cancelled());
        assert_eq!(
            custody.park(&ticket, &mut in_flight),
            Err(ReadRefusal::ConfigurationChanged)
        );
        drop(in_flight);
        assert!(dropped.load(Ordering::SeqCst));
        assert!(custody.idle.is_none());
    }

    #[test]
    fn revocation_after_a_worker_handoff_immediately_retires_the_parked_model() {
        let mut custody = Custody::default();
        let mut model = Some((GteRoute::Cpu, ()));
        let ticket = custody.ticket.clone();
        custody.park(&ticket, &mut model).unwrap();
        assert!(custody.revoke().is_some());
        assert!(ticket.is_cancelled());
        assert!(custody.idle.is_none());
    }
}

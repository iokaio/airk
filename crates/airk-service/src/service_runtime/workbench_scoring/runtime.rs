// SPDX-License-Identifier: Apache-2.0
//! One resident gte session and one bounded waiting attempt.

use super::model::{self, Bundle, Resident};
use airk_core::{
    agent_assist::settings::SettingsApply,
    service::ControlResponse,
    workbench_scoring::{GTE_COLD_MS, GTE_LANE_WAIT_MS, GteRoute, ReadRefusal, ScoringUse},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, oneshot};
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
    pub(super) active: bool,
    pub(super) verified: bool,
    pub(super) model_refusal: Option<ReadRefusal>,
}

struct Custody<T> {
    ticket: CancellationToken,
    idle: Option<T>,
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
    fn revoke(&mut self) -> Option<T> {
        self.ticket.cancel();
        self.observation.active = false;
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
        model: &mut Option<T>,
    ) -> Result<(), ReadRefusal> {
        if ticket.is_cancelled() {
            return Err(ReadRefusal::ConfigurationChanged);
        }
        self.observation.active = model.is_some();
        self.idle = model.take();
        Ok(())
    }
}

pub(super) struct Job {
    pub owner: Weak<super::super::State>,
    pub started: Instant,
    pub purpose: ScoringUse,
    pub expected_revision: String,
    pub ticket: CancellationToken,
    pub query: String,
    pub inputs: Vec<String>,
    pub startup_diagnostics: bool,
}

pub(super) trait ScoreJob<T>: Send + 'static {
    fn admission(&self) -> (Instant, CancellationToken);
    fn settings_current(&self) -> bool;
    fn check_live(&self, context: &ReadAttemptContext) -> Result<(), ReadRefusal>;
    fn attempt(
        &self,
        model: &mut Option<T>,
        options: &CancellationToken,
        context: &ReadAttemptContext,
        deadline: &mut ScoreDeadline,
        verified: &mut bool,
    ) -> Result<Score, ReadRefusal>;
}

fn log_memory_refusal(
    log: &airk_host::service_logs::Log,
    service_limit: u64,
    reserved: u64,
    available: Option<u64>,
) {
    let required_host = model::FIRST_LANE_BYTES + (256 << 20);
    let charge = model::FIRST_LANE_BYTES;
    let free = available.map_or_else(|| "unknown".to_owned(), |n| n.to_string());
    // The structured log accepts lowercase ASCII, digits and underscores, up to 128 bytes.
    let code = format!(
        "gte_host_{required_host}_charge_{charge}_limit_{service_limit}_reserved_{reserved}_available_{free}"
    );
    log.record_code(
        airk_core::service_logs::LogKind::ModelFailed,
        None,
        None,
        Some(&code),
    );
}

fn log_startup_phase(log: &airk_host::service_logs::Log, started: Instant, phase: &str) {
    log.record_code(
        airk_core::service_logs::LogKind::ModelRecovery,
        None,
        None,
        Some(&format!(
            "gte_startup_{phase}_ms_{}",
            started.elapsed().as_millis()
        )),
    );
}

impl Job {
    fn open(&self, deadline: Instant, verified: &mut bool) -> Result<Resident, ReadRefusal> {
        let state = self
            .owner
            .upgrade()
            .ok_or(ReadRefusal::ConfigurationChanged)?;
        let ControlResponse::Resources { observation, .. } = state.supervisor.resource_status()
        else {
            return Err(ReadRefusal::Runtime);
        };
        // Let the accounting actor test both the service limit and fresh OS headroom.
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| ReadRefusal::Runtime)?;
        let (policy, reservation) = model::admit_lanes(
            model::preferred_lanes(observation.logical_cpus, observation.configuration.preset),
            |bytes| {
                runtime
                    .block_on(state.supervisor.reserve_optional(bytes))
                    .ok()
            },
        )
        .inspect_err(|_| {
            log_memory_refusal(
                &state.log,
                observation.memory_limit_bytes,
                observation.memory_reserved_bytes,
                airk_kernel::service_resource_observations::available_memory()
                    .or(observation.available_memory_bytes),
            );
        })?;
        if self.startup_diagnostics {
            log_startup_phase(&state.log, self.started, "admitted");
        }
        let bundle = Bundle::load(deadline)?;
        *verified = true;
        if self.startup_diagnostics {
            log_startup_phase(&state.log, self.started, "verified");
        }
        if Instant::now() >= deadline {
            return Err(ReadRefusal::TimedOut);
        }
        let resident = Resident::open(bundle, policy, Some(reservation))?;
        if self.startup_diagnostics {
            log_startup_phase(&state.log, self.started, "loaded");
        }
        Ok(resident)
    }
}

impl ScoreJob<Resident> for Job {
    fn admission(&self) -> (Instant, CancellationToken) {
        (self.started, self.ticket.clone())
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
        model: &mut Option<Resident>,
        options: &CancellationToken,
        context: &ReadAttemptContext,
        deadline: &mut ScoreDeadline,
        verified: &mut bool,
    ) -> Result<Score, ReadRefusal> {
        self.check_live(context)?;
        if model.is_none() {
            *model = Some(self.open(deadline.end, verified)?);
        }
        self.check_live(context)?;
        if Instant::now() >= deadline.end {
            return Err(ReadRefusal::TimedOut);
        }
        let resident = model.as_mut().ok_or(ReadRefusal::Runtime)?;
        let inputs = &self.inputs[..self.inputs.len().min(GteRoute::Cpu.max_pairs())];
        let scored = resident.score(&self.query, inputs, options, |budget| {
            deadline.select(budget)
        })?;
        Ok(Score {
            eligible: inputs.len(),
            logits: scored.logits,
            passage_tokens: scored.passage_tokens,
            query_tokens: scored.query_tokens,
        })
    }
}

/// The service resource settings that scoring reads: the memory limit for
/// admission and the preset for its thread policy. A change resets the
/// resident session.
pub(in crate::service_runtime) fn resource_policy(
    state: &super::super::State,
) -> Option<(Option<u64>, airk_core::service_resources::ResourcePreset)> {
    if let ControlResponse::Resources { observation, .. } = state.supervisor.resource_status() {
        Some((
            observation.configuration.memory_bytes,
            observation.configuration.preset,
        ))
    } else {
        None
    }
}

/// Start the background load for the ticket generation the caller holds:
/// the current one at service start, else the one its own change minted.
/// Two concurrent changes then start one load each for their own ticket,
/// and the earlier one is already cancelled.
pub(in crate::service_runtime) fn prewarm(
    state: &Arc<super::super::State>,
    ticket: CancellationToken,
) {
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
    let owner = Arc::downgrade(state);
    let expected_revision = settings.revision.clone();
    let warming = Arc::clone(state);
    tokio::spawn(async move {
        let start = Instant::now();
        let startup_diagnostics =
            cfg!(debug_assertions) && std::env::var_os("AIRK_PROCESS_DIAGNOSTICS").is_some();
        if startup_diagnostics {
            log_startup_phase(&warming.log, start, "queued");
        }
        let outcome = warming
            .scoring_runtime
            .warm_up(ticket.clone(), move |started| {
                let job = Job {
                    owner,
                    started,
                    purpose,
                    expected_revision,
                    ticket,
                    query: "Local ranking".into(),
                    inputs: vec!["Rank passages on this device.".into()],
                    startup_diagnostics,
                };
                let context = ReadAttemptContext::new(
                    started + Duration::from_millis(GTE_COLD_MS),
                    CancellationToken::new(),
                );
                (job, context)
            })
            .await;
        if startup_diagnostics {
            let phase = outcome.map_or_else(
                |reason| format!("refused_{reason:?}").to_ascii_lowercase(),
                |_| "ready".into(),
            );
            log_startup_phase(&warming.log, start, &phase);
        }
    });
}

/// The scored rank-order prefix of one request (decision 86).
#[derive(Debug, PartialEq)]
pub(super) struct Score {
    /// The leading candidates offered for scoring.
    pub(super) eligible: usize,
    /// One logit per scored candidate, in ordinary rank order. Fewer than
    /// `eligible` means the deadline ended scoring early.
    pub(super) logits: Vec<f32>,
    /// For each scored candidate: the leading passage tokens scored, when
    /// its passage was shortened.
    pub(super) passage_tokens: Vec<Option<u32>>,
    /// The leading query tokens scored, when the query was shortened.
    pub(super) query_tokens: Option<u32>,
}

/// After the deadline terminates the in-flight pair, the worker has this long
/// to hand back the completed prefix.
const PREFIX_HANDBACK: Duration = Duration::from_millis(250);
pub(super) const SCORING_REPLY_BUDGET: Duration =
    model::MAX_SCORING_BUDGET.saturating_add(PREFIX_HANDBACK);

/// Model opening and pair compilation start under the request's maximum budget.
/// As soon as the pair widths are known, the worker sets the deadline for
/// both inference and the owner waiting for its result.
pub(super) struct ScoreDeadline {
    end: Instant,
    selection: Option<(Instant, oneshot::Sender<Instant>)>,
}

impl ScoreDeadline {
    fn select(&mut self, budget: Duration) -> Instant {
        if let Some((started, notify)) = self.selection.take() {
            self.end = self.end.min(started + budget);
            let _ = notify.send(self.end);
        }
        self.end
    }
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

    /// Apply a scoring-setting change. The second value is the ticket this
    /// change minted when scoring stays requested: the caller starts the
    /// background load with it.
    pub(in crate::service_runtime) fn apply_settings(
        &self,
        request: &SettingsApply,
    ) -> (ControlResponse, Option<CancellationToken>) {
        let response = super::super::agent_hooks::settings_apply(request, true);
        let mut minted = None;
        if let ControlResponse::AgentSettings { document } = &response {
            let mut custody = self.custody();
            let retired = custody.revoke();
            if super::scoring_requested(document) {
                custody.enable();
                minted = Some(custody.ticket.clone());
            }
            drop(custody);
            drop(retired);
        }
        (response, minted)
    }

    pub(in crate::service_runtime) fn ticket(&self) -> CancellationToken {
        self.custody().ticket.clone()
    }

    pub(in crate::service_runtime) fn revoke(&self) {
        let retired = self.custody().revoke();
        drop(retired);
    }

    /// Retire the resident session after a resource change and return the
    /// ticket this change minted, for the caller's background load.
    pub(in crate::service_runtime) fn reset_resources(&self) -> CancellationToken {
        let mut custody = self.custody();
        let retired = custody.revoke();
        custody.enable();
        let minted = custody.ticket.clone();
        drop(custody);
        drop(retired);
        minted
    }

    pub(in crate::service_runtime) async fn close(&self) {
        self.closing.cancel();
        if let Ok(_permit) = self.lane.acquire().await {
            self.revoke();
        }
    }

    /// The background load after service start and after a scoring-setting
    /// or resource change.
    ///
    /// A change cancels the ticket of a warm-up that is still loading, but
    /// that worker keeps the lane until its load returns, and its model is
    /// then dropped. A replacement that waited only the warm budget for the
    /// lane would give up first, and no model would be resident until a
    /// read paid for the cold load. So a warm-up first waits for the lane
    /// with no time limit of its own; the holder is bounded by its own
    /// budget. Its cold budget starts when the lane is free: `request`
    /// receives that instant and builds the job and its context. A read
    /// that takes the lane in between loads the model itself.
    pub(super) async fn warm_up<J: ScoreJob<T>>(
        &self,
        ticket: CancellationToken,
        request: impl FnOnce(Instant) -> (J, ReadAttemptContext),
    ) -> Result<Score, ReadRefusal> {
        tokio::select! {
            biased;
            () = self.closing.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = ticket.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            permit = self.lane.clone().acquire_owned() => drop(permit.map_err(|_| ReadRefusal::Busy)?),
        }
        let (job, context) = request(Instant::now());
        self.run(job, &context, false).await
    }

    pub(super) async fn score(
        &self,
        job: impl ScoreJob<T>,
        context: &ReadAttemptContext,
    ) -> Result<Score, ReadRefusal> {
        self.run(job, context, true).await
    }

    async fn run(
        &self,
        job: impl ScoreJob<T>,
        context: &ReadAttemptContext,
        use_pair_budget: bool,
    ) -> Result<Score, ReadRefusal> {
        let admitted = self
            .admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| ReadRefusal::Busy)?;
        let (started, ticket) = job.admission();
        let lane_deadline = context
            .deadline()
            .min(started + Duration::from_millis(GTE_LANE_WAIT_MS));
        let lane = tokio::select! {
            biased;
            () = self.closing.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = ticket.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = context.cancellation().cancelled() => return Err(ReadRefusal::TimedOut),
            () = tokio::time::sleep_until(lane_deadline.into()) => return Err(ReadRefusal::Busy),
            permit = self.lane.clone().acquire_owned() => permit.map_err(|_| ReadRefusal::Busy)?,
        };
        job.check_live(context)?;
        let model = self.custody().idle.take();
        let ceiling = if use_pair_budget {
            model::MAX_SCORING_BUDGET
        } else {
            Duration::from_millis(GTE_COLD_MS)
        };
        let end = context.deadline().min(started + ceiling);
        let (notify, mut selected) = oneshot::channel();
        let mut deadline = ScoreDeadline {
            end,
            selection: use_pair_budget.then_some((started, notify)),
        };
        let stop = CancellationToken::new();
        let _stop_on_drop = stop.clone().drop_guard();
        let options = stop.clone();
        let custody = self.custody.clone();
        let native_context = context.clone();
        let worker_ticket = ticket.clone();
        let mut task = tokio::task::spawn_blocking(move || {
            let _lane = lane;
            let _admitted = admitted;
            // Bound after the lane, so on every return the session and its
            // memory reservation are released before the lane is. A waiting
            // load can then never reserve beside a superseded resident.
            let mut model = model;
            let mut verified = model.is_some();
            let output = job.attempt(
                &mut model,
                &options,
                &native_context,
                &mut deadline,
                &mut verified,
            );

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
            } else if matches!(output, Err(ReadRefusal::Runtime)) && Instant::now() < deadline.end {
                drop(model.take());
            }
            custody.park(&worker_ticket, &mut model)?;
            drop(custody);
            output.and_then(|score| {
                job.check_live(&native_context)?;
                Ok(score)
            })
        });
        let timer = tokio::time::sleep_until(end.into());
        tokio::pin!(timer);
        let mut awaiting_selection = use_pair_budget;
        loop {
            tokio::select! {
                biased;
                () = self.closing.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
                () = ticket.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
                () = context.cancellation().cancelled() => return Err(ReadRefusal::TimedOut),
                result = &mut task => return result.map_err(|_| ReadRefusal::Runtime)?,
                Ok(chosen) = &mut selected, if awaiting_selection => {
                    awaiting_selection = false;
                    timer.as_mut().reset(chosen.into());
                }
                () = &mut timer => {
                    // Stop the in-flight pairs and collect the finished prefix.
                    stop.cancel();
                    return match tokio::time::timeout(PREFIX_HANDBACK, &mut task).await {
                        Ok(result) => result.map_err(|_| ReadRefusal::Runtime)?,
                        Err(_) => Err(ReadRefusal::TimedOut),
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn gte_memory_refusal_logs_byte_counts_and_preserves_the_public_reason() -> anyhow::Result<()> {
        use airk_core::workbench_scoring::ContextScoring;
        let dir = airk_host::test_support::tempdir()?;
        let control = dir.path().join("private-control");
        airk_host::local_ipc::prepare_root(&control)?;
        let (log, writer) = airk_host::service_logs::Log::start(
            control.clone(),
            airk_core::identity::Incarnation::from_bytes([1; 16]),
        );
        for available in [Some(1_342_177_280), None] {
            log_memory_refusal(&log, 4_294_967_296, 536_870_912, available);
        }
        drop(writer);
        let records = airk_host::service_logs::recent(&control, 8)?.records;
        let mut codes: Vec<_> = records
            .into_iter()
            .map(|r| (r.kind, r.code.unwrap()))
            .collect();
        codes.sort_by(|a, b| a.1.cmp(&b.1));
        let prefix =
            "gte_host_1610612736_charge_1342177280_limit_4294967296_reserved_536870912_available_";
        assert_eq!(
            codes,
            [
                (
                    airk_core::service_logs::LogKind::ModelFailed,
                    format!("{prefix}1342177280")
                ),
                (
                    airk_core::service_logs::LogKind::ModelFailed,
                    format!("{prefix}unknown")
                ),
            ]
        );
        assert_eq!(
            serde_json::to_value(ContextScoring::Ordinary {
                reason: ReadRefusal::InsufficientHostMemory
            })?,
            serde_json::json!({"state":"ordinary", "reason":"insufficient_host_memory"})
        );
        Ok(())
    }

    #[cfg(feature = "gte-model-tests")]
    #[tokio::test]
    async fn gte_settings_revocation_during_a_long_pair_holds_the_charge_until_settled()
    -> anyhow::Result<()> {
        use airk_core::{identity::Incarnation, service_resources::ResourceConfiguration};
        use airk_kernel::service_resources::Resources;
        struct LongPair {
            ticket: CancellationToken,
            entered: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
            resume: Mutex<std::sync::mpsc::Receiver<()>>,
        }
        impl ScoreJob<Resident> for LongPair {
            fn admission(&self) -> (Instant, CancellationToken) {
                (Instant::now(), self.ticket.clone())
            }
            fn settings_current(&self) -> bool {
                !self.ticket.is_cancelled()
            }
            fn check_live(&self, _: &ReadAttemptContext) -> Result<(), ReadRefusal> {
                Ok(())
            }
            fn attempt(
                &self,
                model: &mut Option<Resident>,
                stop: &CancellationToken,
                _: &ReadAttemptContext,
                _: &mut ScoreDeadline,
                _: &mut bool,
            ) -> Result<Score, ReadRefusal> {
                let mut stage = 0;
                model.as_ref().unwrap().qualify_long_pair(|| {
                    stage += 1;
                    if stage == 3 {
                        // Attention in block zero has returned. Hold the handoff so the
                        // test observes custody while real synchronous compute is pending.
                        self.entered
                            .lock()
                            .unwrap()
                            .take()
                            .unwrap()
                            .send(())
                            .unwrap();
                        self.resume
                            .lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(10))
                            .unwrap();
                    }
                    if stop.is_cancelled() {
                        Err(ReadRefusal::TimedOut)
                    } else {
                        Ok(())
                    }
                })?;
                panic!("revoked long pair completed")
            }
        }
        let owner = Arc::new(Owner::default());
        let resources = Resources::new(ResourceConfiguration::default(), 8, Some(16 << 30))?;
        let before = resources.snapshot().memory_reserved_bytes;
        let charge = resources.reserve_optional(
            Incarnation::from_bytes([1; 16]),
            model::FIRST_LANE_BYTES,
            Some(8 << 30),
        )?;
        let bundle = Bundle::load(Instant::now() + Duration::from_secs(60))
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        let resident =
            Resident::open(bundle, 1, Some(charge)).map_err(|r| anyhow::anyhow!("{r:?}"))?;
        let ticket = owner.ticket();
        owner.custody().park(&ticket, &mut Some(resident)).unwrap();
        let (entered, at_boundary) = tokio::sync::oneshot::channel();
        let (resume_tx, resume) = std::sync::mpsc::channel();
        let job = LongPair {
            ticket,
            entered: Mutex::new(Some(entered)),
            resume: Mutex::new(resume),
        };
        let active = Arc::clone(&owner);
        let task = tokio::spawn(async move {
            active
                .score(
                    job,
                    &ReadAttemptContext::new(
                        Instant::now() + Duration::from_secs(30),
                        CancellationToken::new(),
                    ),
                )
                .await
        });
        tokio::time::timeout(Duration::from_secs(10), at_boundary).await??;
        let current = owner.reset_resources();
        assert!(!current.is_cancelled());
        assert_eq!(task.await?, Err(ReadRefusal::ConfigurationChanged));
        assert_eq!(owner.lane.available_permits(), 0);
        assert_eq!(
            resources.snapshot().memory_reserved_bytes,
            before + model::FIRST_LANE_BYTES
        );
        resume_tx.send(())?;
        let _settled =
            tokio::time::timeout(Duration::from_secs(10), owner.lane.acquire()).await??;
        assert_eq!(resources.snapshot().memory_reserved_bytes, before);
        assert!(owner.custody().idle.is_none());
        Ok(())
    }

    /// A job whose worker scores two of four pairs before the deadline, then
    /// either hands the prefix back or stays blocked until released.
    struct PrefixJob {
        ticket: CancellationToken,
        started: Instant,
        hold: Option<std::sync::mpsc::Receiver<()>>,
        selected: Mutex<Option<oneshot::Sender<()>>>,
        stopped: Mutex<Option<oneshot::Sender<()>>>,
    }

    impl ScoreJob<()> for PrefixJob {
        fn admission(&self) -> (Instant, CancellationToken) {
            (self.started, self.ticket.clone())
        }

        fn settings_current(&self) -> bool {
            !self.ticket.is_cancelled()
        }

        fn check_live(&self, _context: &ReadAttemptContext) -> Result<(), ReadRefusal> {
            Ok(())
        }

        fn attempt(
            &self,
            model: &mut Option<()>,
            options: &CancellationToken,
            _context: &ReadAttemptContext,
            deadline: &mut ScoreDeadline,
            _verified: &mut bool,
        ) -> Result<Score, ReadRefusal> {
            *model = Some(());
            // The third pair is in flight until the owner cancels it.
            deadline.select(Duration::from_secs(6));
            self.selected
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(())
                .unwrap();
            tokio::runtime::Handle::current().block_on(options.cancelled());
            self.stopped
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(())
                .unwrap();
            if let Some(hold) = &self.hold {
                let _ = hold.recv();
            }
            Ok(Score {
                eligible: 4,
                logits: vec![0.25, 0.75],
                passage_tokens: vec![None, Some(300)],
                query_tokens: None,
            })
        }
    }

    fn prefix_request(
        scorer: &Owner<()>,
        hold: Option<std::sync::mpsc::Receiver<()>>,
    ) -> (
        PrefixJob,
        ReadAttemptContext,
        oneshot::Receiver<()>,
        oneshot::Receiver<()>,
    ) {
        // A resident model and a request using the injected Tokio clock.
        let ticket = scorer.ticket();
        scorer.custody().park(&ticket, &mut Some(())).unwrap();
        let started = tokio::time::Instant::now().into_std();
        let context = ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(30),
            CancellationToken::new(),
        );
        let (selected, did_select) = oneshot::channel();
        let (stopped, did_stop) = oneshot::channel();
        let job = PrefixJob {
            ticket: scorer.ticket(),
            started,
            hold,
            selected: Mutex::new(Some(selected)),
            stopped: Mutex::new(Some(stopped)),
        };
        (job, context, did_select, did_stop)
    }

    #[tokio::test(start_paused = true)]
    async fn gte_the_deadline_returns_the_scored_prefix_instead_of_a_timeout() {
        let scorer = Arc::new(Owner::<()>::default());
        let (job, context, selected, stopped) = prefix_request(&scorer, None);
        let active = scorer.clone();
        let result = tokio::spawn(async move { active.score(job, &context).await });
        selected.await.unwrap();
        tokio::time::advance(Duration::from_secs(6) + Duration::from_millis(1)).await;
        stopped.await.unwrap();
        let score = result.await.unwrap().unwrap();
        assert_eq!(
            score,
            Score {
                eligible: 4,
                logits: vec![0.25, 0.75],
                passage_tokens: vec![None, Some(300)],
                query_tokens: None,
            }
        );
        assert!(scorer.observe().active);
    }

    #[tokio::test(start_paused = true)]
    async fn gte_a_worker_that_does_not_hand_back_in_time_is_a_timeout() {
        let scorer = Arc::new(Owner::<()>::default());
        let (release, hold) = std::sync::mpsc::channel();
        let (job, context, selected, stopped) = prefix_request(&scorer, Some(hold));
        let active = scorer.clone();
        let result = tokio::spawn(async move { active.score(job, &context).await });
        selected.await.unwrap();
        tokio::time::advance(Duration::from_secs(6) + Duration::from_millis(1)).await;
        stopped.await.unwrap();
        tokio::time::advance(PREFIX_HANDBACK + Duration::from_millis(1)).await;
        assert_eq!(result.await.unwrap(), Err(ReadRefusal::TimedOut));
        // The worker still owns the lane until it settles.
        assert!(scorer.busy());
        release.send(()).unwrap();
    }

    /// A stand-in session. Its release can be held open by the test, and it
    /// records when the release has finished.
    struct Model(Arc<AtomicBool>, Option<std::sync::mpsc::Receiver<()>>);

    impl Drop for Model {
        fn drop(&mut self) {
            if let Some(gate) = &self.1 {
                let _ = gate.recv();
            }
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// A job whose cold load stays in the worker until the test releases it.
    #[derive(Default)]
    struct LoadJob {
        ticket: CancellationToken,
        started: Option<Instant>,
        /// Signals that the worker holds the lane and is about to load.
        entered: Option<tokio::sync::mpsc::UnboundedSender<()>>,
        /// Keeps the load in the worker until the test sends.
        hold: Option<std::sync::mpsc::Receiver<()>>,
        /// Set once the model this job loads has been released.
        dropped: Arc<AtomicBool>,
        /// Holds the release of this job's model open until the test sends.
        release_gate: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        /// The predecessor's release flag, and what it read when this job
        /// began to load, which is where the real job reserves memory.
        predecessor: Option<(Arc<AtomicBool>, Arc<AtomicBool>)>,
        loads: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl ScoreJob<Model> for LoadJob {
        fn admission(&self) -> (Instant, CancellationToken) {
            (self.started.expect("admitted job"), self.ticket.clone())
        }

        fn settings_current(&self) -> bool {
            !self.ticket.is_cancelled()
        }

        fn check_live(&self, _context: &ReadAttemptContext) -> Result<(), ReadRefusal> {
            Ok(())
        }

        fn attempt(
            &self,
            model: &mut Option<Model>,
            _options: &CancellationToken,
            _context: &ReadAttemptContext,
            _deadline: &mut ScoreDeadline,
            _verified: &mut bool,
        ) -> Result<Score, ReadRefusal> {
            if let Some((released, seen)) = &self.predecessor {
                seen.store(released.load(Ordering::SeqCst), Ordering::SeqCst);
            }
            if let Some(entered) = &self.entered {
                let _ = entered.send(());
            }
            if let Some(hold) = &self.hold {
                let _ = hold.recv();
            }
            if model.is_none() {
                self.loads.fetch_add(1, Ordering::SeqCst);
                *model = Some(Model(
                    self.dropped.clone(),
                    self.release_gate.lock().unwrap().take(),
                ));
            }
            Ok(Score {
                eligible: 1,
                logits: vec![0.5],
                passage_tokens: vec![None],
                query_tokens: None,
            })
        }
    }

    impl LoadJob {
        fn request(mut self, started: Instant) -> (Self, ReadAttemptContext) {
            self.started = Some(started);
            let context = ReadAttemptContext::new(
                started + Duration::from_millis(GTE_COLD_MS),
                CancellationToken::new(),
            );
            (self, context)
        }
    }

    /// A resource change during the startup load. The superseded warm-up
    /// keeps the lane past the warm budget and until its session is fully
    /// released; the replacement waits for both, starts its budget only
    /// then, and ends with a resident model.
    #[tokio::test]
    async fn a_warm_up_restarted_during_a_slow_cold_load_still_parks_the_model() {
        let scorer = Arc::new(Owner::<Model>::default());
        let (entered, mut loading) = tokio::sync::mpsc::unbounded_channel();
        let (finish_load, hold) = std::sync::mpsc::channel();
        let (finish_release, release_gate) = std::sync::mpsc::channel();
        let first_released = Arc::new(AtomicBool::new(false));
        let first = tokio::spawn({
            let scorer = scorer.clone();
            let ticket = scorer.ticket();
            let job = LoadJob {
                ticket: ticket.clone(),
                entered: Some(entered),
                hold: Some(hold),
                dropped: first_released.clone(),
                release_gate: Mutex::new(Some(release_gate)),
                ..LoadJob::default()
            };
            async move { scorer.warm_up(ticket, |started| job.request(started)).await }
        });
        tokio::time::timeout(Duration::from_secs(10), loading.recv())
            .await
            .expect("the first warm-up must reach its load")
            .unwrap();

        let replacement = scorer.reset_resources();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(10), first)
                .await
                .expect("the superseded warm-up must return")
                .unwrap(),
            Err(ReadRefusal::ConfigurationChanged)
        );
        // Its worker is still loading and still owns the lane.
        assert_eq!(scorer.lane.available_permits(), 0);

        let built = Arc::new(AtomicBool::new(false));
        let second_released = Arc::new(AtomicBool::new(false));
        let predecessor_was_released = Arc::new(AtomicBool::new(false));
        let mut second = tokio::spawn({
            let scorer = scorer.clone();
            let built = built.clone();
            let job = LoadJob {
                ticket: replacement.clone(),
                dropped: second_released.clone(),
                predecessor: Some((first_released.clone(), predecessor_was_released.clone())),
                ..LoadJob::default()
            };
            async move {
                scorer
                    .warm_up(replacement, |started| {
                        built.store(true, Ordering::SeqCst);
                        job.request(started)
                    })
                    .await
            }
        });
        // The replacement waits for the lane instead of giving up, and its
        // budget has not started.
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut second)
                .await
                .is_err()
        );
        assert!(!built.load(Ordering::SeqCst));

        // The superseded load returns, and its session is being released.
        // The lane stays held for that whole release, so the replacement
        // still cannot start, and so cannot reserve memory beside it.
        finish_load.send(()).unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut second)
                .await
                .is_err()
        );
        assert!(!built.load(Ordering::SeqCst));
        assert!(!first_released.load(Ordering::SeqCst));

        finish_release.send(()).unwrap();
        let score = tokio::time::timeout(Duration::from_secs(10), second)
            .await
            .expect("the replacement warm-up must finish")
            .unwrap();
        assert!(score.is_ok(), "{score:?}");
        assert!(predecessor_was_released.load(Ordering::SeqCst));
        assert!(first_released.load(Ordering::SeqCst));
        assert!(!second_released.load(Ordering::SeqCst));
        assert!(scorer.observe().active);
        assert!(scorer.custody().idle.is_some());
    }

    /// Two changes land before either background load starts. Each load
    /// carries the ticket its own change minted, so the earlier one is
    /// already cancelled and only one load runs for the current generation.
    #[tokio::test]
    async fn concurrent_changes_start_one_warm_up_for_the_current_ticket() {
        let scorer = Arc::new(Owner::<Model>::default());
        let loads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let earlier = scorer.reset_resources();
        let later = scorer.reset_resources();
        assert!(earlier.is_cancelled() && !later.is_cancelled());

        let warm = |ticket: CancellationToken| {
            let scorer = scorer.clone();
            let job = LoadJob {
                ticket: ticket.clone(),
                loads: loads.clone(),
                ..LoadJob::default()
            };
            tokio::spawn(
                async move { scorer.warm_up(ticket, |started| job.request(started)).await },
            )
        };
        let (first, second) = (warm(earlier), warm(later));
        let (first, second) = tokio::time::timeout(Duration::from_secs(10), async {
            (first.await.unwrap(), second.await.unwrap())
        })
        .await
        .expect("both warm-ups must return");
        assert_eq!(first, Err(ReadRefusal::ConfigurationChanged));
        assert!(second.is_ok(), "{second:?}");
        assert_eq!(loads.load(Ordering::SeqCst), 1);
        assert!(scorer.observe().active);
    }

    #[tokio::test]
    async fn revocation_cancels_the_active_ticket_and_retires_the_model_when_the_run_settles() {
        let mut custody = Custody::default();
        let dropped = Arc::new(AtomicBool::new(false));
        let ticket = custody.ticket.clone();
        let mut model = Some(Model(dropped.clone(), None));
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
        let mut model = Some(());
        let ticket = custody.ticket.clone();
        custody.park(&ticket, &mut model).unwrap();
        assert!(custody.revoke().is_some());
        assert!(ticket.is_cancelled());
        assert!(custody.idle.is_none());
    }
}

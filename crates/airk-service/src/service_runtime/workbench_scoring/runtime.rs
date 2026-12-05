// SPDX-License-Identifier: Apache-2.0
//! One resident gte session and one bounded waiting attempt.

use super::model::{self, Bundle, Resident};
use airk_core::{
    agent_assist::settings::SettingsApply,
    service::ControlResponse,
    workbench_scoring::{GTE_COLD_MS, GTE_WARM_MS, GteRoute, ReadRefusal, ScoringUse},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use ort::session::RunOptions;
use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

pub(in crate::service_runtime) struct Owner {
    lane: Arc<Semaphore>,
    admission: Arc<Semaphore>,
    custody: Arc<Mutex<Custody<Resident>>>,
    closing: CancellationToken,
}

impl Default for Owner {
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

impl Job {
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

    fn open(&self, route: GteRoute, deadline: Instant) -> Result<Resident, ReadRefusal> {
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
        if Instant::now() >= deadline {
            return Err(ReadRefusal::TimedOut);
        }
        Resident::open(bundle, route)
    }
}

pub(super) struct Score {
    pub(super) route: GteRoute,
    pub(super) logits: Vec<f32>,
}

impl Owner {
    fn custody(&self) -> std::sync::MutexGuard<'_, Custody<Resident>> {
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

    pub(in crate::service_runtime) async fn close(&self) {
        self.closing.cancel();
        if let Ok(_permit) = self.lane.acquire().await {
            self.revoke();
        }
    }

    pub(super) async fn score(
        &self,
        job: Job,
        context: &ReadAttemptContext,
    ) -> Result<Score, ReadRefusal> {
        let admitted = self
            .admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| ReadRefusal::Busy)?;
        let ticket = job.ticket.clone();
        let warm_deadline = context
            .deadline()
            .min(job.started + Duration::from_millis(GTE_WARM_MS));
        let lane = tokio::select! {
            biased;
            () = self.closing.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = ticket.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = context.cancellation().cancelled() => return Err(ReadRefusal::TimedOut),
            () = tokio::time::sleep_until(warm_deadline.into()) => return Err(ReadRefusal::Busy),
            permit = self.lane.clone().acquire_owned() => permit.map_err(|_| ReadRefusal::Busy)?,
        };
        job.check_live(context)?;
        let mut model = self.custody().idle.take();
        let warm = model.as_ref().is_some_and(|(route, _)| *route == job.route);
        let deadline = if warm {
            warm_deadline
        } else {
            context
                .deadline()
                .min(job.started + Duration::from_millis(GTE_COLD_MS))
        };
        let options = Arc::new(RunOptions::new().map_err(|_| ReadRefusal::Runtime)?);
        let _stop = StopOnDrop(options.clone());
        let custody = self.custody.clone();
        let native_context = context.clone();
        let mut task = tokio::task::spawn_blocking(move || {
            let _lane = lane;
            let _admitted = admitted;
            let output = (|| {
                job.check_live(&native_context)?;
                if !warm {
                    drop(model.take());
                    let resident = job.open(job.route, deadline)?;
                    model = Some((resident.route, resident));
                }
                job.check_live(&native_context)?;
                if Instant::now() >= deadline {
                    return Err(ReadRefusal::TimedOut);
                }
                let (route, model) = model.as_mut().ok_or(ReadRefusal::Runtime)?;
                let inputs = &job.inputs[..job.inputs.len().min(route.max_pairs())];
                let logits = model.score(&job.query, inputs, &options, deadline)?;
                Ok(Score {
                    route: *route,
                    logits,
                })
            })();

            if !job.settings_current() {
                return Err(ReadRefusal::ConfigurationChanged);
            }
            let mut custody = custody.lock().map_err(|_| ReadRefusal::Runtime)?;
            if job.ticket.is_cancelled() {
                return Err(ReadRefusal::ConfigurationChanged);
            }
            if model.is_some() {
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
            custody.park(&job.ticket, &mut model)?;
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
    use std::sync::atomic::{AtomicBool, Ordering};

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

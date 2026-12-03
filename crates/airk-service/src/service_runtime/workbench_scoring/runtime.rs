// SPDX-License-Identifier: Apache-2.0
//! One resident native scoring session and one bounded waiting attempt.

use super::acquisition;
use crate::scoring_qualification::producer::resident::Resident;
use airk_core::{
    agent_assist::settings::{SettingsApply, store},
    identity::Sha256Digest,
    service::ControlResponse,
    workbench_scoring::{Backend, Profile, ReadRefusal, SEARCH_KEY},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use ort::session::RunOptions;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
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

// The GPU lane is exclusive. An active run owns its model locally so policy
// changes can revoke its ticket without waiting on a lock held by native code.
struct Custody<T> {
    ticket: CancellationToken,
    gpu_policy: Option<bool>,
    idle: Option<(Sha256Digest, T)>,
}

impl<T> Default for Custody<T> {
    fn default() -> Self {
        Self {
            ticket: CancellationToken::new(),
            gpu_policy: None,
            idle: None,
        }
    }
}

impl<T> Custody<T> {
    fn revoke(&mut self) -> Option<(Sha256Digest, T)> {
        self.ticket.cancel();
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
        model: &mut Option<(Sha256Digest, T)>,
    ) -> Result<(), ReadRefusal> {
        if ticket.is_cancelled() {
            return Err(ReadRefusal::ConfigurationChanged);
        }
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
    pub profile: Profile,
    pub profile_digest: Sha256Digest,
    pub control: PathBuf,
    pub expected_revision: String,
    pub ticket: CancellationToken,
    pub query: String,
    pub inputs: Vec<String>,
}

fn scoring_enabled() -> bool {
    store().is_some_and(|store| super::enabled(&store.document(""), SEARCH_KEY))
}

impl Job {
    fn settings_current(&self, context: &ReadAttemptContext) -> bool {
        !self.ticket.is_cancelled()
            && super::presentation::settings_match(&self.expected_revision)
            && (self.profile.runtime.backend == Backend::Cpu || self.gpu_allowed())
            && context.check_delivery_live().is_ok()
    }

    fn gpu_allowed(&self) -> bool {
        self.owner
            .upgrade()
            .is_some_and(|state| super::gpu_allowed(&state))
    }
}

impl Owner {
    pub(super) fn busy(&self) -> bool {
        self.admission.available_permits() < 2
    }

    pub(in crate::service_runtime) fn apply_settings(
        &self,
        request: &SettingsApply,
    ) -> ControlResponse {
        let mut custody = self
            .custody
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let response = super::super::agent_hooks::settings_apply(request, true);
        let idle = if let ControlResponse::AgentSettings { document } = &response {
            if super::enabled(document, SEARCH_KEY) {
                custody.enable();
                None
            } else {
                custody.revoke()
            }
        } else {
            None
        };
        drop(custody);
        drop(idle);
        response
    }

    pub(in crate::service_runtime) fn settings_changed(&self, gpu_allowed: bool) {
        let mut custody = self
            .custody
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        custody.gpu_policy = Some(gpu_allowed);
        let enabled = scoring_enabled();
        let idle = if gpu_allowed && enabled {
            None
        } else {
            custody.revoke()
        };
        // The old GPU ticket stays canceled. A new request can use the
        // independently admitted CPU profile after GPU opt-out.
        if enabled {
            custody.enable();
        }
        drop(custody);
        drop(idle);
    }

    pub(super) fn gpu_policy_permits(&self) -> bool {
        self.custody
            .lock()
            .is_ok_and(|custody| custody.gpu_policy != Some(false))
    }

    pub(super) fn ticket(&self) -> CancellationToken {
        self.custody
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ticket
            .clone()
    }

    pub(in crate::service_runtime) fn revoke(&self) {
        let idle = self
            .custody
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .revoke();
        drop(idle);
    }

    pub(super) fn exclusive_acquisition(&self) -> Result<OwnedSemaphorePermit, &'static str> {
        let permit = self
            .lane
            .clone()
            .try_acquire_owned()
            .map_err(|_| "scoring_busy")?;
        let idle = self
            .custody
            .lock()
            .map_err(|_| "scoring_unavailable")?
            .idle
            .take();
        drop(idle);
        Ok(permit)
    }

    pub(in crate::service_runtime) async fn close(&self) {
        self.closing.cancel();
        if let Ok(_permit) = self.lane.acquire().await {
            self.revoke();
        }
    }

    pub(super) async fn score(
        &self,
        mut job: Job,
        context: &ReadAttemptContext,
    ) -> Result<Vec<[f32; 2]>, ReadRefusal> {
        let admitted = self
            .admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| ReadRefusal::Busy)?;
        let ticket = job.ticket.clone();
        let start = job.started;
        let warm_deadline = context
            .deadline()
            .min(start + Duration::from_millis(job.profile.limits.warm_ms.into()));
        let lane = tokio::select! {
            biased;
            () = self.closing.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = ticket.cancelled() => return Err(ReadRefusal::ConfigurationChanged),
            () = context.cancellation().cancelled() => return Err(ReadRefusal::TimedOut),
            () = tokio::time::sleep_until(warm_deadline.into()) => return Err(ReadRefusal::Busy),
            permit = self.lane.clone().acquire_owned() => permit.map_err(|_| ReadRefusal::Busy)?,
        };
        if !job.settings_current(context) {
            return Err(ReadRefusal::ConfigurationChanged);
        }
        let model = self
            .custody
            .lock()
            .map_err(|_| ReadRefusal::Runtime)?
            .idle
            .take();
        let is_warm = model
            .as_ref()
            .is_some_and(|(digest, _)| *digest == job.profile_digest);
        let deadline = if is_warm {
            warm_deadline
        } else {
            context
                .deadline()
                .min(start + Duration::from_millis(job.profile.limits.cold_ms.into()))
        };
        let options = Arc::new(RunOptions::new().map_err(|_| ReadRefusal::Runtime)?);
        let _stop = StopOnDrop(options.clone());
        let custody = self.custody.clone();
        let native_context = context.clone();
        let mut task = tokio::task::spawn_blocking(move || {
            let _lane = lane;
            let _admitted = admitted;
            let mut model = model;
            let output = (|| {
                if !job.settings_current(&native_context) {
                    return Err(ReadRefusal::ConfigurationChanged);
                }
                let path = acquisition::ready_model_path(&job.control, &job.profile)?;
                if !is_warm {
                    drop(model.take());
                    model = Some((job.profile_digest, Resident::open(&job.profile, &path)?));
                }
                if !job.settings_current(&native_context) {
                    return Err(ReadRefusal::ConfigurationChanged);
                }
                if Instant::now() >= deadline {
                    return Err(ReadRefusal::TimedOut);
                }
                model.as_mut().ok_or(ReadRefusal::Runtime)?.1.score(
                    &job.query,
                    std::mem::take(&mut job.inputs),
                    &job.profile.limits,
                    &options,
                )
            })();

            if !job.settings_current(&native_context) {
                return Err(ReadRefusal::ConfigurationChanged);
            }
            if matches!(output, Err(ReadRefusal::Integrity))
                || (Instant::now() < deadline && matches!(output, Err(ReadRefusal::Runtime)))
            {
                drop(model.take());
            }
            let mut custody = custody.lock().map_err(|_| ReadRefusal::Runtime)?;
            custody.park(&job.ticket, &mut model)?;
            output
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
        let mut model = Some((Sha256Digest::from_bytes([1; 32]), Model(dropped.clone())));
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
        let mut model = Some((Sha256Digest::from_bytes([1; 32]), ()));
        let ticket = custody.ticket.clone();
        custody.park(&ticket, &mut model).unwrap();
        assert!(custody.revoke().is_some());
        assert!(ticket.is_cancelled());
        assert!(custody.idle.is_none());
    }
}

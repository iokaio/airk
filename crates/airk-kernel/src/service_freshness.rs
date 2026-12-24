// SPDX-License-Identifier: Apache-2.0
//! Fenced cached source metadata; no registry I/O on the evidence path.
use crate::Kernel;
use airk_core::{
    index_freshness::SourceObservation,
    service::{ProjectRegistration, WorkerIdentity},
    service_watch::WatchReading,
};
use anyhow::{Result, ensure};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_AGE: Duration = Duration::from_secs(5);
/// The watcher's report about this kernel's folder at the moment of the call,
/// from memory shared with the service. `None` if no watcher speaks for it.
pub type WatchNow = Arc<dyn Fn() -> Option<WatchReading> + Send + Sync>;
pub(crate) struct Cache {
    identity: WorkerIdentity,
    watch_now: WatchNow,
    sample: Mutex<Option<(Instant, SourceObservation)>>,
    #[cfg(test)]
    fixed_test_time: Option<Instant>,
}
impl Cache {
    pub(crate) fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(now) = self.fixed_test_time {
            return now;
        }
        Instant::now()
    }
    /// What still holds of the latest sample, and whether it is recent enough to
    /// speak for now. What the watcher reports is compared on every call, so a
    /// withdrawal takes effect at once, whenever the next sample arrives.
    pub(crate) fn read(&self, now: Instant) -> Option<(SourceObservation, bool)> {
        let sample = self.sample.lock().ok()?;
        let (observed, value) = sample.as_ref()?;
        let live = now.saturating_duration_since(*observed) < MAX_AGE;
        let value = value.clone();
        drop(sample);
        Some((value.confirmed_by((self.watch_now)().as_ref()), live))
    }
    fn update(
        &self,
        identity: WorkerIdentity,
        value: Option<SourceObservation>,
        now: Instant,
    ) -> Result<()> {
        ensure!(
            identity == self.identity,
            "foreign service freshness generation"
        );
        if let Some(value) = &value {
            value.validate()?;
        }
        *self
            .sample
            .lock()
            .map_err(|_| anyhow::anyhow!("service freshness cache unavailable"))? =
            value.map(|value| (now, value));
        Ok(())
    }
}
impl Kernel {
    pub fn with_service_freshness(
        mut self,
        identity: WorkerIdentity,
        watch_now: WatchNow,
    ) -> Result<Self> {
        ensure!(
            self.service_collection.is_some()
                && self.service_freshness.is_none()
                && identity.fencing_generation > 0,
            "service freshness requires a fresh service-bound kernel"
        );
        let binding = ProjectRegistration::new(
            self.root
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("source root is not UTF-8"))?
                .into(),
            self.data_root
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("data root is not UTF-8"))?
                .into(),
            self.collection.clone(),
        )?
        .binding;
        ensure!(
            binding == identity.project,
            "foreign service freshness scope"
        );
        self.service_freshness = Some(Arc::new(Cache {
            identity,
            watch_now,
            sample: Mutex::new(None),
            #[cfg(test)]
            fixed_test_time: None,
        }));
        Ok(self)
    }
    #[cfg(test)]
    pub(crate) fn freeze_service_freshness_clock(&mut self, now: Instant) {
        let cache = self
            .service_freshness
            .as_mut()
            .expect("service freshness installed");
        Arc::get_mut(cache)
            .expect("test owns the cache")
            .fixed_test_time = Some(now);
    }

    pub fn observe_service_freshness(
        &self,
        identity: WorkerIdentity,
        sample: Option<SourceObservation>,
    ) -> Result<()> {
        let cache = self
            .service_freshness
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("service freshness not installed"))?;
        cache.update(identity, sample, cache.now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        index_freshness::{AttemptOutcome, FailureCode, RefreshJob, SourceAttempt, WatchEvidence},
        service_watch::{WatchMark, WatchReading},
    };

    fn reading() -> WatchReading {
        WatchReading {
            report: 1,
            mark: WatchMark {
                watcher: Incarnation::from_bytes([7; 16]),
                configuration_epoch: 1,
                gap_epoch: Some(2),
                changes: 3,
            },
            pending: false,
            roots: None,
            closed: None,
        }
    }

    fn sample() -> SourceObservation {
        SourceObservation {
            observed_unix_ms: 1_000,
            watch: WatchEvidence::Native,
            configuration_epoch: 1,
            reading: Some(reading()),
            pending: false,
            paused: false,
            active: Some(RefreshJob {
                job_id: Sha256Digest::from_bytes([5; 32]),
                processed: 1,
                total: Some(2),
            }),
            attempt: None,
        }
    }

    #[test]
    fn a_cached_sample_is_fenced_and_stops_being_live_when_it_expires() -> Result<()> {
        let identity = WorkerIdentity {
            service: Incarnation::from_bytes([1; 16]),
            worker: Incarnation::from_bytes([2; 16]),
            project: Sha256Digest::from_bytes([3; 32]),
            fencing_generation: 4,
        };
        let cache = Cache {
            identity,
            watch_now: Arc::new(|| Some(reading())),
            sample: Mutex::new(None),
            fixed_test_time: None,
        };
        let now = Instant::now();
        assert_eq!(cache.read(now), None);
        cache.update(identity, Some(sample()), now)?;
        assert_eq!(cache.read(now), Some((sample(), true)));
        let last_moment = now + MAX_AGE - Duration::from_nanos(1);
        assert_eq!(cache.read(last_moment), Some((sample(), true)));
        assert_eq!(cache.read(now + MAX_AGE), Some((sample(), false)));
        let foreign = WorkerIdentity {
            fencing_generation: 5,
            ..identity
        };
        assert!(cache.update(foreign, None, now).is_err());
        let mut invalid = sample();
        invalid.active.as_mut().unwrap().processed = 3;
        assert!(cache.update(identity, Some(invalid), now).is_err());
        assert_eq!(cache.read(now), Some((sample(), true)));
        cache.update(identity, None, now)?;
        assert_eq!(cache.read(now), None);
        Ok(())
    }

    #[test]
    fn cache_binding_rejects_another_collection_and_is_shared_by_kernel_clones() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("source");
        let data = directory.path().join("data");
        std::fs::create_dir(&root)?;
        std::fs::create_dir(&data)?;
        let root = root.canonicalize()?;
        let data = data.canonicalize()?;
        let binding = ProjectRegistration::new(
            root.to_str().unwrap().into(),
            data.to_str().unwrap().into(),
            "one".into(),
        )?
        .binding;
        let identity = WorkerIdentity {
            service: Incarnation::from_bytes([1; 16]),
            worker: Incarnation::from_bytes([2; 16]),
            project: binding,
            fencing_generation: 1,
        };
        let kernel = Kernel::open_service_collection(&root, Some(data.clone()), "one")?;
        let other = ProjectRegistration::new(
            root.to_str().unwrap().into(),
            data.to_str().unwrap().into(),
            "two".into(),
        )?
        .binding;
        assert!(
            kernel
                .clone()
                .with_service_freshness(
                    WorkerIdentity {
                        project: other,
                        ..identity
                    },
                    Arc::new(|| None),
                )
                .is_err()
        );
        let kernel = kernel.with_service_freshness(identity, Arc::new(|| None))?;
        let mut value = sample();
        value.active = None;
        value.attempt = Some(SourceAttempt {
            job: Some(Sha256Digest::from_bytes([6; 32])),
            attempt: Some(1),
            outcome: AttemptOutcome::Failed,
            publication: None,
            failure: Some(FailureCode::SourceUnavailable),
        });
        kernel.observe_service_freshness(identity, Some(value))?;
        assert_eq!(
            kernel.clone().index_freshness().failure,
            Some(FailureCode::SourceUnavailable)
        );
        assert!(
            kernel
                .observe_service_freshness(
                    WorkerIdentity {
                        fencing_generation: 2,
                        ..identity
                    },
                    None
                )
                .is_err()
        );
        assert_eq!(
            kernel.index_freshness().failure,
            Some(FailureCode::SourceUnavailable)
        );
        Ok(())
    }
}

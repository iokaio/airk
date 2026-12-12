// SPDX-License-Identifier: Apache-2.0
//! Owner-private timing for one combined status request.
use airk_core::index_catalog::IndexId;
use std::{
    collections::VecDeque,
    fmt::Write,
    future::Future,
    sync::{Arc, Mutex},
    time::Instant,
};

const MAX_PHASES: usize = 48;

struct Phase {
    elapsed_us: u128,
    name: &'static str,
    index: Option<IndexId>,
    code: Option<String>,
}

struct Trace {
    started: Instant,
    phases: VecDeque<Phase>,
    omitted: usize,
}

impl Trace {
    fn mark(&mut self, name: &'static str, index: Option<IndexId>, code: Option<String>) {
        if self.phases.len() == MAX_PHASES {
            self.phases.pop_front();
            self.omitted += 1;
        }
        self.phases.push_back(Phase {
            elapsed_us: self.started.elapsed().as_micros(),
            name,
            index,
            code,
        });
    }
}

tokio::task_local! {
    static CURRENT: Arc<Mutex<Trace>>;
}

pub(crate) struct CombinedStatusTiming(Arc<Mutex<Trace>>);

impl CombinedStatusTiming {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(Trace {
            started: Instant::now(),
            phases: VecDeque::new(),
            omitted: 0,
        })))
    }

    pub(crate) fn mark(&self, name: &'static str) {
        if let Ok(mut trace) = self.0.lock() {
            trace.mark(name, None, None);
        }
    }

    pub(crate) async fn observe<T>(&self, observation: impl Future<Output = T>) -> T {
        CURRENT.scope(self.0.clone(), observation).await
    }

    pub(crate) fn member_observer(
        self,
        index: IndexId,
    ) -> airk_host::read_attempt::member::StatusPhaseObserver {
        Arc::new(move |phase| {
            if let Ok(mut trace) = self.0.try_lock() {
                trace.mark(phase, Some(index), None);
            }
        })
    }

    pub(crate) fn finish_observation(&self) {
        if let Ok(mut trace) = self.0.try_lock() {
            trace.mark("frontend_observation_finished", None, None);
        }
    }

    pub(crate) fn enqueue_failure(
        self,
        log: &airk_host::service_logs::Log,
        deadline: Instant,
        code: &'static str,
    ) {
        let Ok(trace) = self.0.try_lock() else { return };
        let deadline_us = deadline
            .saturating_duration_since(trace.started)
            .as_micros();
        let mut detail = format!(
            "combined status timing: observation_deadline_us={deadline_us} omitted_phases={}\n",
            trace.omitted
        );
        for phase in &trace.phases {
            let _ = write!(detail, "{}us {}", phase.elapsed_us, phase.name);
            if let Some(index) = phase.index {
                let _ = write!(detail, " index={index}");
            }
            if let Some(code) = &phase.code {
                let _ = write!(detail, " code={code}");
            }
            detail.push('\n');
        }
        drop(trace);
        log.try_record_service_error("combined_status_timing", code, detail);
    }
}

pub(crate) fn current() -> Option<CombinedStatusTiming> {
    CURRENT
        .try_with(|trace| CombinedStatusTiming(trace.clone()))
        .ok()
}

pub(crate) fn mark(name: &'static str, index: Option<IndexId>) {
    let _ = CURRENT.try_with(|trace| {
        if let Ok(mut trace) = trace.lock() {
            trace.mark(name, index, None);
        }
    });
}

pub(crate) fn setup_error(index: IndexId, code: impl FnOnce() -> String) {
    let _ = CURRENT.try_with(|trace| {
        if let Ok(mut trace) = trace.lock() {
            trace.mark("member_connection_failed", Some(index), Some(code()));
        }
    });
}

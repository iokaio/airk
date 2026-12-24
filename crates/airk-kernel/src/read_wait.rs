// SPDX-License-Identifier: Apache-2.0
//! The short wait of a read for a selection lock or a database that is busy. A
//! writer holds them for moments, often right after the refresh whose result
//! the caller now reads.
use crate::Kernel;
use airk_store::service::collection::only_busy;
use anyhow::Result;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// No try starts later than this after the first one.
const LIMIT: Duration = Duration::from_millis(250);
const PAUSE: Duration = Duration::from_millis(5);

/// Whether the caller of a read still waits for it at the given time.
pub(crate) type ReadWait = Arc<dyn Fn(Instant) -> bool + Send + Sync>;

impl Kernel {
    /// End the short waits of this read with its deadline, or when its caller
    /// leaves. `waits` says whether the caller still waits at the given time.
    pub fn with_read_wait(
        mut self,
        waits: impl Fn(Instant) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.read_wait = Some(Arc::new(waits));
        self
    }

    /// Repeat `step` while its only fault is a lock or a database that is busy.
    /// Any other result, and the last busy one, is returned as it is.
    pub(crate) fn while_busy<T>(&self, step: impl FnMut() -> Result<T>) -> Result<T> {
        let waits = |at| self.read_wait.as_ref().is_none_or(|waits| waits(at));
        while_busy(step, waits, Instant::now, std::thread::sleep)
    }
}

fn while_busy<T>(
    mut step: impl FnMut() -> Result<T>,
    waits: impl Fn(Instant) -> bool,
    now: impl Fn() -> Instant,
    pause: impl Fn(Duration),
) -> Result<T> {
    let end = now() + LIMIT;
    loop {
        let result = step();
        let next = now() + PAUSE;
        if !matches!(&result, Err(error) if only_busy(error)) || next > end || !waits(next) {
            return result;
        }
        pause(PAUSE);
        if !waits(now()) {
            return result;
        }
    }
}

#[cfg(test)]
mod tests;

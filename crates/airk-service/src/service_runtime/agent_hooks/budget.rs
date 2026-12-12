// SPDX-License-Identifier: Apache-2.0
//! One admission for a resolution, with cooperative bounds inside CPU and file scans.

use std::{
    cell::Cell,
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;

pub(super) const FALLBACK_RESERVE: Duration = Duration::from_millis(100);

#[must_use = "stopped resolutions must not deliver a partial result"]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    Busy,
    Late,
    Cancelled,
    Limit,
    Failed,
}

#[derive(Clone, Copy)]
pub(super) struct StopToken<'a> {
    cancel: &'a AtomicBool,
    deadline: Option<Instant>,
}

impl<'a> StopToken<'a> {
    pub(super) fn new(cancel: &'a AtomicBool, deadline: Option<Instant>) -> Self {
        Self { cancel, deadline }
    }

    pub(super) fn checkpoint(self) -> Result<(), Stop> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        if self.deadline.is_some_and(|until| Instant::now() >= until) {
            return Err(Stop::Late);
        }
        Ok(())
    }

    pub(super) fn flag(self) -> &'a AtomicBool {
        self.cancel
    }
}

#[derive(Clone, Copy)]
pub(super) struct ScanLimits {
    pub(super) matches: usize,
    pub(super) bytes: usize,
}

pub(super) struct ScanBudget<'a> {
    token: StopToken<'a>,
    remaining_matches: Cell<usize>,
    remaining_bytes: Cell<usize>,
    stopped: Cell<Option<Stop>>,
}

impl<'a> ScanBudget<'a> {
    pub(super) fn new(token: StopToken<'a>, limits: ScanLimits) -> Self {
        Self {
            token,
            remaining_matches: Cell::new(limits.matches),
            remaining_bytes: Cell::new(limits.bytes),
            stopped: Cell::new(None),
        }
    }

    pub(super) fn token(&self) -> StopToken<'a> {
        self.token
    }

    /// What is left, so a later stage of the same resolution can continue the one budget.
    pub(super) fn remaining(&self) -> ScanLimits {
        ScanLimits {
            matches: self.remaining_matches.get(),
            bytes: self.remaining_bytes.get(),
        }
    }

    pub(super) fn charge_matches(&self, count: usize) -> Result<(), Stop> {
        self.charge(&self.remaining_matches, count)
    }

    pub(super) fn charge_bytes(&self, count: usize) -> Result<(), Stop> {
        self.charge(&self.remaining_bytes, count)
    }

    fn charge(&self, remaining: &Cell<usize>, count: usize) -> Result<(), Stop> {
        self.checkpoint()?;
        let Some(left) = remaining.get().checked_sub(count) else {
            self.stopped.set(Some(Stop::Limit));
            return Err(Stop::Limit);
        };
        remaining.set(left);
        Ok(())
    }

    pub(super) fn checkpoint(&self) -> Result<(), Stop> {
        if let Some(error) = self.stopped.get() {
            return Err(error);
        }
        self.token
            .checkpoint()
            .inspect_err(|&error| self.stopped.set(Some(error)))
    }

    /// Check and charge every chunk of up to 1 KiB, with a caller-supplied hard bound.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "Phase 6C installs the consumers")
    )]
    pub(super) fn byte_chunks<'b, 's>(
        &'b self,
        bytes: &'s [u8],
        bound: usize,
    ) -> Result<ByteChunks<'b, 'a, 's>, Stop> {
        self.checkpoint()?;
        if bytes.len() > bound {
            self.stopped.set(Some(Stop::Limit));
            return Err(Stop::Limit);
        }
        Ok(ByteChunks {
            budget: self,
            chunks: bytes.chunks(1024),
            done: false,
        })
    }

    pub(super) fn iter<I: IntoIterator>(&self, items: I) -> Checked<'_, 'a, I::IntoIter> {
        Checked {
            budget: self,
            items: items.into_iter(),
            done: false,
        }
    }
}

#[must_use = "a checked scan only runs when iterated"]
pub(super) struct Checked<'b, 'a, I> {
    budget: &'b ScanBudget<'a>,
    items: I,
    done: bool,
}

impl<I: Iterator> Iterator for Checked<'_, '_, I> {
    type Item = Result<I::Item, Stop>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        if let Err(error) = self.budget.checkpoint() {
            self.done = true;
            return Some(Err(error));
        }
        let Some(item) = self.items.next() else {
            self.done = true;
            return None;
        };
        match self.budget.charge_matches(1) {
            Ok(()) => Some(Ok(item)),
            Err(error) => {
                self.done = true;
                Some(Err(error))
            }
        }
    }
}

#[must_use = "a bounded byte scan only runs when iterated"]
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) struct ByteChunks<'b, 'a, 's> {
    budget: &'b ScanBudget<'a>,
    chunks: std::slice::Chunks<'s, u8>,
    done: bool,
}

impl<'s> Iterator for ByteChunks<'_, '_, 's> {
    type Item = Result<&'s [u8], Stop>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let chunk = self.chunks.next();
        let result = match chunk {
            Some(bytes) => self.budget.charge_bytes(bytes.len()).map(|()| Some(bytes)),
            None => self.budget.checkpoint().map(|()| None),
        };
        match result {
            Ok(Some(bytes)) => Some(Ok(bytes)),
            Ok(None) => {
                self.done = true;
                None
            }
            Err(stop) => {
                self.done = true;
                Some(Err(stop))
            }
        }
    }
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) fn checked_u64(text: &str) -> Option<u64> {
    decimal(text, false)
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) fn checked_usize(text: &str) -> Option<usize> {
    decimal(text, false)
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) fn checked_i64(text: &str) -> Option<i64> {
    decimal(text, true)
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
fn decimal<T: std::str::FromStr>(text: &str, signed: bool) -> Option<T> {
    let digits = if signed {
        text.strip_prefix('-').unwrap_or(text)
    } else {
        text
    };
    if !(1..=20).contains(&digits.len()) || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

pub(super) struct Gate {
    sessions: Mutex<BTreeSet<String>>,
    limit: usize,
}

impl Default for Gate {
    fn default() -> Self {
        Self::new(2)
    }
}

impl Gate {
    #[cfg(test)]
    pub(super) fn job_count(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }

    pub(super) fn new(limit: usize) -> Self {
        Self {
            sessions: Mutex::new(BTreeSet::new()),
            limit,
        }
    }
}

struct Slot {
    gate: Arc<Gate>,
    session: String,
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.gate.sessions.lock() {
            sessions.remove(&self.session);
        }
    }
}

pub(super) struct Resolution {
    slot: Arc<Slot>,
    cancel: Arc<AtomicBool>,
    cutoff: Instant,
}

impl Drop for Resolution {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Resolution {
    pub(super) fn begin(
        gate: &Arc<Gate>,
        session: String,
        deadline: Instant,
        reserve: Duration,
    ) -> Result<Self, Stop> {
        let cutoff = deadline.checked_sub(reserve).ok_or(Stop::Late)?;
        if Instant::now() >= cutoff {
            return Err(Stop::Late);
        }
        let mut sessions = gate.sessions.lock().map_err(|_| Stop::Failed)?;
        if sessions.len() >= gate.limit || !sessions.insert(session.clone()) {
            return Err(Stop::Busy);
        }
        Ok(Self {
            slot: Arc::new(Slot {
                gate: Arc::clone(gate),
                session,
            }),
            cancel: Arc::new(AtomicBool::new(false)),
            cutoff,
        })
    }

    pub(super) fn deadline(&self) -> Instant {
        self.cutoff
    }

    /// Charge processing of a bounded index reply on the hook thread against this resolution.
    pub(super) fn foreground_budget(&self, limits: ScanLimits) -> ScanBudget<'_> {
        ScanBudget::new(StopToken::new(&self.cancel, Some(self.cutoff)), limits)
    }

    pub(super) async fn search<T>(&mut self, future: impl Future<Output = T>) -> Result<T, Stop> {
        let token = StopToken::new(&self.cancel, Some(self.cutoff));
        token.checkpoint()?;
        within(self.cutoff, future).await.ok_or(Stop::Late)
    }

    pub(super) async fn blocking<T: Send + 'static>(
        &mut self,
        limits: ScanLimits,
        job: impl FnOnce(&ScanBudget<'_>) -> T + Send + 'static,
    ) -> Result<T, Stop> {
        StopToken::new(&self.cancel, Some(self.cutoff)).checkpoint()?;
        struct CancelIfDropped(Option<Arc<AtomicBool>>);
        impl Drop for CancelIfDropped {
            fn drop(&mut self) {
                if let Some(flag) = &self.0 {
                    flag.store(true, Ordering::Relaxed);
                }
            }
        }
        let mut waiting = CancelIfDropped(Some(Arc::clone(&self.cancel)));
        let (slot, cancel, cutoff) = (
            Arc::clone(&self.slot),
            Arc::clone(&self.cancel),
            self.cutoff,
        );
        let worker = tokio::task::spawn_blocking(move || {
            let _held_until_exit = slot;
            let budget = ScanBudget::new(StopToken::new(&cancel, Some(cutoff)), limits);
            let value = job(&budget);
            budget.checkpoint()?;
            Ok(value)
        });
        let value = self.search(worker).await?.map_err(|_| Stop::Failed)??;
        waiting.0 = None;
        Ok(value)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Run<T> {
    Busy,
    Late,
    Failed,
    Done(T),
}

/// Compatibility for existing single-stage consumers.
pub(super) async fn run<T: Send + 'static>(
    gate: &Arc<Gate>,
    session: String,
    deadline: Instant,
    job: impl FnOnce(&AtomicBool) -> T + Send + 'static,
) -> Run<T> {
    let result = async {
        let mut plan = Resolution::begin(gate, session, deadline, FALLBACK_RESERVE)?;
        plan.blocking(
            ScanLimits {
                matches: usize::MAX,
                bytes: usize::MAX,
            },
            move |scan| job(scan.token().flag()),
        )
        .await
    }
    .await;
    match result {
        Ok(value) => Run::Done(value),
        Err(Stop::Busy) => Run::Busy,
        Err(Stop::Late | Stop::Cancelled) => Run::Late,
        Err(Stop::Failed | Stop::Limit) => Run::Failed,
    }
}

pub(super) async fn within<T>(deadline: Instant, future: impl Future<Output = T>) -> Option<T> {
    if Instant::now() >= deadline {
        return None;
    }
    tokio::time::timeout_at(deadline, future).await.ok()
}

#[cfg(test)]
mod tests;

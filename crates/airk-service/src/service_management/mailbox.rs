// SPDX-License-Identifier: Apache-2.0
//! One bounded request queue. The maintenance worker can wake its owner even
//! when every request slot is occupied.
use super::{Envelope, maintenance::RegistryOwner};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex,
        mpsc::{RecvTimeoutError, TrySendError},
    },
    time::{Duration, Instant},
};

pub(super) struct Queued {
    pub request: Envelope,
    pub admitted: Instant,
    needs_owner: bool,
}

impl Queued {
    pub(super) fn observation_deadline(&self, dispatched: Instant, saved_turn: bool) -> Instant {
        let reply = self.admitted + airk_core::service::REGISTRY_OBSERVATION_REPLY_BUDGET;
        // Leave the actor time to send the result before the waiting caller expires.
        let deliver_by = reply - Duration::from_millis(250);
        let pure_read = matches!(
            &self.request,
            Envelope::Request(method, _, _) | Envelope::Looked(method, _, _, _)
                if method.is_saved_registry_observation()
        );
        let dispatch_budget = if !self.needs_owner && (saved_turn || pure_read) {
            Duration::from_millis(500)
        } else {
            // Owner reconciliation and rollback previews keep their ordinary
            // SQLite allowance.
            Duration::from_secs(2)
        };
        deliver_by.min(dispatched + dispatch_budget)
    }
}

pub(super) enum Turn {
    Finished(Box<RegistryOwner>),
    WorkerStopped,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum WaitFor {
    Requests,
    Maintenance,
    DrainAccepted,
}

pub(super) enum Event {
    Request(Queued),
    Maintenance(Turn),
    Closed,
    Timeout,
}

struct State {
    requests: VecDeque<Queued>,
    maintenance: Option<Turn>,
    observing: Option<usize>,
    sender_open: bool,
    receiver_open: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    capacity: usize,
}

pub(super) struct Sender(Arc<Shared>);
pub(super) struct Receiver(Arc<Shared>);
pub(super) struct Completion(Arc<Shared>);

pub(super) fn channel(capacity: usize) -> (Sender, Receiver) {
    let shared = Arc::new(Shared {
        state: Mutex::new(State {
            requests: VecDeque::new(),
            maintenance: None,
            observing: None,
            sender_open: true,
            receiver_open: true,
        }),
        changed: Condvar::new(),
        capacity,
    });
    (Sender(shared.clone()), Receiver(shared))
}

impl Sender {
    pub(super) fn try_send(&self, request: Envelope) -> Result<(), TrySendError<Envelope>> {
        let mut state = self.0.state.lock().unwrap();
        if !state.receiver_open {
            return Err(TrySendError::Disconnected(request));
        }
        if state.requests.len() + usize::from(state.observing.is_some()) >= self.0.capacity {
            return Err(TrySendError::Full(request));
        }
        state.requests.push_back(Queued {
            request,
            admitted: Instant::now(),
            needs_owner: false,
        });
        self.0.changed.notify_one();
        Ok(())
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.0.state.lock().unwrap().sender_open = false;
        self.0.changed.notify_one();
    }
}

impl Completion {
    pub(super) fn return_owner(&self, owner: Turn) {
        let mut state = self.0.state.lock().unwrap();
        if state.receiver_open {
            debug_assert!(state.maintenance.is_none());
            state.maintenance = Some(owner);
            self.0.changed.notify_one();
        }
    }
}

impl Receiver {
    pub(super) fn completion(&self) -> Completion {
        Completion(self.0.clone())
    }

    /// With the mutable owner at maintenance, select only independently
    /// observable requests. Everything else stays in its original queue slot.
    pub(super) fn next(&self, wait: WaitFor, until: Option<Instant>) -> Event {
        let mut state = self.0.state.lock().unwrap();
        loop {
            if let Some(owner) = state.maintenance.take() {
                return Event::Maintenance(owner);
            }
            let request = if wait == WaitFor::Maintenance {
                let pos = state
                    .requests
                    .iter()
                    .position(|entry| !entry.needs_owner && entry.request.is_saved_observation());
                state.observing = pos;
                pos.and_then(|pos| state.requests.remove(pos))
            } else {
                state.requests.pop_front()
            };
            if let Some(entry) = request {
                return Event::Request(entry);
            }
            if wait == WaitFor::Requests && !state.sender_open {
                return Event::Closed;
            }
            state = match until {
                Some(deadline) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Event::Timeout;
                    }
                    self.0.changed.wait_timeout(state, remaining).unwrap().0
                }
                None => self.0.changed.wait(state).unwrap(),
            };
        }
    }

    /// An observation can discover that live owner reconciliation is required.
    /// Its slot remains reserved until it is returned or explicitly settled.
    pub(super) fn settle_observation(&self, deferred: Option<Queued>) {
        let mut state = self.0.state.lock().unwrap();
        let position = state.observing.take().expect("one observation in progress");
        if let Some(mut entry) = deferred {
            entry.needs_owner = true;
            // Preserve admission order among held mutations and observations.
            state.requests.insert(position, entry);
        }
    }

    pub(super) fn recv_timeout(&self, timeout: Duration) -> Result<Envelope, RecvTimeoutError> {
        match self.next(WaitFor::Requests, Some(Instant::now() + timeout)) {
            Event::Request(entry) => Ok(entry.request),
            Event::Closed => Err(RecvTimeoutError::Disconnected),
            Event::Timeout => Err(RecvTimeoutError::Timeout),
            Event::Maintenance(_) => unreachable!("ordinary receive requires settled maintenance"),
        }
    }

    #[cfg(test)]
    pub(super) fn try_recv(&self) -> Result<Envelope, RecvTimeoutError> {
        self.recv_timeout(Duration::ZERO)
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.receiver_open = false;
        state.requests.clear();
        state.maintenance.take();
    }
}

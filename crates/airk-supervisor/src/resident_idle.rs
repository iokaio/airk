// SPDX-License-Identifier: Apache-2.0
//! In-memory agreement between a supervisor and one worker generation.

use std::{
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// A foreground caller holds this across setup retries. Only weak references
/// travel through the actors, so an abandoned call cannot cause a later exit.
#[derive(Debug)]
pub struct ResidentRead {
    live: Arc<AtomicBool>,
    deadline: Instant,
}

impl ResidentRead {
    pub fn new(budget: Duration) -> Self {
        Self {
            live: Arc::new(AtomicBool::new(true)),
            deadline: Instant::now() + budget,
        }
    }

    pub fn demand(&self) -> ResidentDemand {
        ResidentDemand {
            live: DemandLife::Read(Arc::downgrade(&self.live)),
            deadline: self.deadline,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ResidentDemand {
    live: DemandLife,
    deadline: Instant,
}

#[derive(Clone, Debug)]
enum DemandLife {
    Read(Weak<AtomicBool>),
    OneShot(Arc<AtomicBool>),
}

impl ResidentDemand {
    /// A single brokerage call can receive a refusal before the idle owner
    /// wakes. Its offer may be considered for at most one second from issue.
    pub(crate) fn one_shot(now: Instant) -> Self {
        Self {
            live: DemandLife::OneShot(Arc::new(AtomicBool::new(true))),
            deadline: now + Duration::from_secs(1),
        }
    }

    pub(crate) fn live(&self, now: Instant) -> bool {
        now < self.deadline
            && self
                .owner()
                .is_some_and(|read| read.load(Ordering::Acquire))
    }

    fn owner(&self) -> Option<Arc<AtomicBool>> {
        match &self.live {
            DemandLife::Read(read) => read.upgrade(),
            DemandLife::OneShot(read) => Some(read.clone()),
        }
    }

    /// The supervisor saw this attempt wait for resident resources.
    pub(crate) fn wait(&self, now: Instant) -> bool {
        now < self.deadline
            && self.owner().is_some_and(|read| {
                read.store(true, Ordering::Release);
                true
            })
    }

    /// Setup stopped before reaching resident admission. The next attempt may
    /// enter the queue again only when the supervisor observes it waiting.
    pub fn withdraw(&self) {
        if let Some(read) = self.owner() {
            read.store(false, Ordering::Release);
        }
    }

    pub(crate) fn same_read(&self, other: &Self) -> bool {
        match (&self.live, &other.live) {
            (DemandLife::Read(first), DemandLife::Read(second)) => first.ptr_eq(second),
            (DemandLife::OneShot(first), DemandLife::OneShot(second)) => Arc::ptr_eq(first, second),
            _ => false,
        }
    }
}

#[derive(Default)]
pub(crate) struct ResidentIdle {
    state: Mutex<State>,
    pub(crate) changed: tokio::sync::Notify,
}

#[derive(Default)]
struct State {
    since: Option<Instant>,
    offer: Option<Arc<ResidentDemand>>,
    retiring: bool,
}

impl ResidentIdle {
    pub(crate) fn publish(&self, since: Option<Instant>) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .since = since;
    }

    pub(crate) fn candidate(&self) -> Option<Instant> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.retiring || state.offer.is_some() {
            return None;
        }
        state.since
    }

    pub(crate) fn offer(&self, demand: ResidentDemand) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.retiring || state.since.is_none() || state.offer.is_some() {
            return false;
        }
        state.offer = Some(Arc::new(demand));
        self.changed.notify_one();
        true
    }

    pub(crate) fn has_offer_or_exit(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.retiring
            || state
                .offer
                .as_ref()
                .is_some_and(|offer| offer.live(Instant::now()))
    }

    pub(crate) fn retiring(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retiring
    }

    /// Starting real work and agreeing to retire are mutually exclusive.
    /// Only the supervisor sends commands, and it cannot make a new offer
    /// between installing a scope and granting its connection.
    pub(crate) fn reuse(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.offer = None;
        !state.retiring
    }

    pub(crate) fn consider(&self, can_exit: impl FnOnce() -> bool) -> bool {
        let offered = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.offer.clone()
        };
        let Some(offered) = offered else {
            return false;
        };
        let can_exit = offered.live(Instant::now()) && can_exit();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        // A new setup or another offer may have arrived during the saved-work check.
        if state
            .offer
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(&offered, current))
        {
            state.retiring = can_exit && offered.live(Instant::now());
            state.offer = None;
        }
        state.retiring
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_setup_and_idle_exit_cannot_both_win() {
        let owner = ResidentIdle::default();
        let waiting = ResidentRead::new(Duration::from_secs(1));
        owner.publish(Some(Instant::now()));
        owner.offer(waiting.demand());

        // A setup arrives while the owner is checking the saved job queue.
        assert!(!owner.consider(|| owner.reuse()));
        assert!(!owner.has_offer_or_exit());

        owner.offer(waiting.demand());
        assert!(owner.consider(|| true));
        assert!(owner.has_offer_or_exit());
        assert!(!owner.reuse());
        assert!(owner.candidate().is_none());
    }

    #[test]
    fn one_shot_demand_has_a_fixed_grace_and_an_early_failure_can_withdraw() {
        let now = Instant::now();
        let grace = ResidentDemand::one_shot(now);
        let offer = grace.clone();
        drop(grace);
        assert!(offer.live(now + Duration::from_millis(999)));
        assert!(!offer.live(now + Duration::from_secs(1)));

        let read = ResidentRead::new(Duration::from_secs(5));
        let waiting = read.demand();
        waiting.withdraw();
        assert!(!waiting.live(now));
        assert!(read.demand().wait(now));
        assert!(waiting.live(now));
    }

    #[test]
    fn a_canceled_or_expired_wait_does_not_retire_a_worker() {
        let owner = ResidentIdle::default();
        let waiting = ResidentRead::new(Duration::from_secs(1));
        owner.publish(Some(Instant::now()));
        owner.offer(waiting.demand());
        assert!(!owner.consider(|| {
            drop(waiting);
            true
        }));
        assert!(owner.reuse());

        let expired = ResidentRead::new(Duration::ZERO);
        owner.offer(expired.demand());
        assert!(!owner.consider(|| panic!("an expired read asked the owner to exit")));
        assert!(owner.reuse());
    }
}

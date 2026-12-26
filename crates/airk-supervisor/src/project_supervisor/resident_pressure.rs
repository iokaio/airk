// SPDX-License-Identifier: Apache-2.0

use super::{
    ChildWorker, ProjectBinding, ResidentDemand, ServiceRegistry, WorkerIdentity,
    WorkerResourceDrains,
};
use airk_kernel::service_resources::Resources;
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

/// A sleeping caller can hold one place briefly. A status call has three seconds.
const WAITING_TURN: Duration = Duration::from_millis(500);
const FAST_EXIT_POLL: Duration = Duration::from_millis(500);

struct Waiter {
    project: ProjectBinding,
    reads: Vec<ResidentDemand>,
    until: Instant,
}

struct Exit {
    waiting: ProjectBinding,
    victim: WorkerIdentity,
    fast_until: Instant,
}

#[derive(Default)]
pub(super) struct Pressure {
    waiting: VecDeque<Waiter>,
    leaving: Option<Exit>,
}

impl Pressure {
    pub(super) fn prune(&mut self, now: Instant) {
        self.waiting.retain_mut(|waiter| {
            waiter.reads.retain(|demand| demand.live(now));
            now < waiter.until && !waiter.reads.is_empty()
        });
    }

    pub(super) fn holds_place(&self, project: ProjectBinding, free: usize) -> bool {
        let ahead = self
            .waiting
            .iter()
            .take_while(|waiter| waiter.project != project)
            .count();
        free <= ahead
    }

    pub(super) fn wait(&mut self, project: ProjectBinding, demand: &ResidentDemand, now: Instant) {
        if !demand.wait(now) {
            return;
        }
        if let Some(waiter) = self
            .waiting
            .iter_mut()
            .find(|waiter| waiter.project == project)
        {
            waiter.until = now + WAITING_TURN;
            if !waiter.reads.iter().any(|read| read.same_read(demand)) {
                waiter.reads.push(demand.clone());
            }
        } else {
            self.waiting.push_back(Waiter {
                project,
                reads: vec![demand.clone()],
                until: now + WAITING_TURN,
            });
        }
    }

    pub(super) fn admitted(
        &mut self,
        project: ProjectBinding,
        workers: &BTreeMap<ProjectBinding, ChildWorker>,
    ) {
        // Capacity may have opened without the offered exit. Withdraw an
        // offer that is still provisional; an accepted exit retains its charge.
        if let Some(exit) = &self.leaving
            && exit.waiting == project
            && workers.get(&exit.victim.project).is_some_and(|owner| {
                owner.identity == Some(exit.victim) && owner.resume_resident().is_ok()
            })
        {
            self.leaving = None;
        }
        self.waiting.retain(|waiter| waiter.project != project);
    }

    pub(super) fn exit_pending(&self) -> bool {
        self.leaving.is_some()
    }

    pub(super) fn poll_delay(&self, now: Instant) -> Duration {
        if self
            .leaving
            .as_ref()
            .is_some_and(|exit| now < exit.fast_until)
        {
            Duration::from_millis(25)
        } else {
            Duration::from_millis(250)
        }
    }

    pub(super) fn observe_exit(
        &mut self,
        workers: &BTreeMap<ProjectBinding, ChildWorker>,
        drains: &WorkerResourceDrains,
    ) {
        let Some(exit) = &self.leaving else {
            return;
        };
        let offered_or_agreed = workers.get(&exit.victim.project).is_some_and(|worker| {
            worker.identity == Some(exit.victim)
                && worker
                    .scope
                    .as_ref()
                    .is_some_and(|scope| scope.idle.has_offer_or_exit())
        });
        let still_charged =
            drains.contains(exit.victim) && !drains.released(exit.victim).unwrap_or(false);
        if !offered_or_agreed && !still_charged {
            self.leaving = None;
        }
    }

    pub(super) fn ask_for_exit(
        &mut self,
        workers: &BTreeMap<ProjectBinding, ChildWorker>,
        resources: &Resources,
        saved: &ServiceRegistry,
        now: Instant,
    ) -> bool {
        if self.exit_pending() {
            return true;
        }
        let Some(waiter) = self.waiting.front() else {
            return false;
        };
        let candidate = workers
            .values()
            .filter_map(|worker| {
                let identity = worker.identity?;
                let project = identity.project;
                if project == waiter.project
                    || worker.derived
                    || worker.exiting
                    || worker.catalog_pending.is_some()
                    || worker.catalog_quarantined
                    || worker.read_settlement.is_some()
                    || worker
                        .catalog_gate
                        .as_ref()
                        .is_some_and(|gate| gate.require_worker_start(project).is_err())
                    || resources.running(project).is_some()
                {
                    return None;
                }
                let idle = &worker.scope.as_ref()?.idle;
                Some((idle.candidate()?, identity, idle))
            })
            .filter(|(_, identity, _)| {
                saved
                    .has_unsettled_work(identity.project)
                    .is_ok_and(|unsettled| !unsettled)
            })
            .min_by_key(|(since, identity, _)| (*since, identity.project));
        if let Some((_, victim, idle)) = candidate
            && let Some(demand) = waiter.reads.iter().find(|demand| demand.live(now))
            && idle.offer(demand.clone())
        {
            self.leaving = Some(Exit {
                waiting: waiter.project,
                victim,
                fast_until: now + FAST_EXIT_POLL,
            });
        }
        self.exit_pending()
    }
}

#[cfg(test)]
mod tests;

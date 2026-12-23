// SPDX-License-Identifier: Apache-2.0
//! Schedule a single mutable owner between ordinary requests and bounded
//! maintenance. Independent Store observations remain serviceable during a turn.
use super::{
    mailbox::{self, Event, Turn, WaitFor},
    maintenance::{Context, RegistryOwner},
    observation::SavedObservations,
    receive_checkpoint_frozen,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    time::Instant,
};

pub(super) struct Actor {
    pub context: Context,
    pub receiver: mailbox::Receiver,
    pub observations: SavedObservations,
    pub recovery_fenced: bool,
    pub checkpoint_freeze: Arc<AtomicBool>,
    pub checkpoint_ack: Arc<AtomicBool>,
}

impl Actor {
    pub(super) fn run(
        &self,
        state: RegistryOwner,
        ready: impl FnOnce(bool),
        #[cfg(test)] before_first_maintenance: Option<Box<dyn FnOnce() + Send>>,
    ) {
        std::thread::scope(|scope| {
            let (jobs, turns) = sync_channel::<Box<RegistryOwner>>(1);
            let completion = self.receiver.completion();
            let context = &self.context;
            let worker = std::thread::Builder::new()
                .name("airk-registry-maintenance".into())
                .spawn_scoped(scope, move || {
                    #[cfg(test)]
                    let mut before_first_maintenance = before_first_maintenance;
                    while let Ok(mut state) = turns.recv() {
                        let turn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            #[cfg(test)]
                            if let Some(entered) = before_first_maintenance.take() {
                                entered();
                            }
                            airk_host::service_logs::with_registry_write_log(&context.root, || {
                                state.maintain(context);
                            });
                            state
                        }));
                        match turn {
                            Ok(state) => completion.return_owner(Turn::Finished(state)),
                            Err(_) => {
                                completion.return_owner(Turn::WorkerStopped);
                                break;
                            }
                        }
                    }
                });
            ready(worker.is_ok());
            if worker.is_ok() {
                self.context.source.changed();
                airk_host::service_logs::with_registry_write_log(&self.context.root, || {
                    self.serve(state, jobs);
                });
            }
        });
    }

    fn recovery_closed(&self) -> bool {
        self.recovery_fenced
            && airk_host::checkpoint_fence::admission_closed(&self.context.root).unwrap_or(true)
    }

    fn frozen(&self, state: &RegistryOwner) -> bool {
        self.recovery_closed()
            || self.checkpoint_freeze.load(Ordering::Acquire)
                && self.context.active.load(Ordering::Acquire) == 0
                && !self.context.unread.load(Ordering::Acquire)
                && !self.context.plans.load(Ordering::Acquire)
                && state.missing_work.is_empty()
    }

    fn serve(&self, state: RegistryOwner, jobs: SyncSender<Box<RegistryOwner>>) {
        let ctx = &self.context;
        let mut owner = Some(Box::new(state));
        let mut offer_queued = false;
        loop {
            if let Some(state) = owner.as_ref() {
                if self.frozen(state) {
                    if !receive_checkpoint_frozen(
                        &self.receiver,
                        &self.checkpoint_ack,
                        &ctx.active,
                        &ctx.missing,
                        || {},
                    ) {
                        break;
                    }
                    continue;
                }
                self.checkpoint_ack.store(false, Ordering::Release);
                if !offer_queued && Instant::now() >= state.next_tick {
                    ctx.unread.store(true, Ordering::Release);
                    if jobs
                        .send(owner.take().expect("settled registry owner"))
                        .is_err()
                    {
                        ctx.unread.store(false, Ordering::Release);
                        break;
                    }
                }
            }
            offer_queued = false;
            let wait = match &owner {
                None => WaitFor::Maintenance,
                Some(state) if !state.missing_work.is_empty() => WaitFor::DrainAccepted,
                Some(_) => WaitFor::Requests,
            };
            match self
                .receiver
                .next(wait, owner.as_ref().map(|state| state.next_tick))
            {
                Event::Maintenance(turn) => {
                    let Turn::Finished(state) = turn else {
                        // Nothing reads the registry any more.
                        ctx.unread.store(false, Ordering::Release);
                        break;
                    };
                    owner = Some(state);
                    // Offer queued commands a turn before a second overdue maintenance job.
                    offer_queued = true;
                }
                Event::Request(queued) => match &mut owner {
                    Some(state) => state.dispatch(queued, ctx),
                    None => {
                        let frozen = self.checkpoint_freeze.load(Ordering::Acquire)
                            || self.recovery_closed();
                        let deferred =
                            self.observations
                                .serve(&ctx.root, queued, &ctx.active, frozen);
                        self.receiver.settle_observation(deferred);
                    }
                },
                Event::Timeout => {}
                Event::Closed => break,
            }
        }
    }
}

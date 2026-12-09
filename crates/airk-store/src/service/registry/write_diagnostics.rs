// SPDX-License-Identifier: Apache-2.0
//! Bounded, owner-private timing of explicit registry writer transactions.
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::{
    cell::RefCell,
    ops::Deref,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub struct RegistryWriteTiming {
    pub site: &'static str,
    pub acquire: Duration,
    pub hold: Duration,
    pub commit: Duration,
    pub outcome: &'static str,
}

type Sink = Rc<dyn Fn(RegistryWriteTiming)>;

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

struct LogScope(Option<Sink>);
impl Drop for LogScope {
    fn drop(&mut self) {
        let previous = self.0.take();
        let _ = SINK.try_with(|sink| sink.replace(previous));
    }
}

pub fn with_registry_write_log<T>(
    log: impl Fn(RegistryWriteTiming) + 'static,
    work: impl FnOnce() -> T,
) -> T {
    let _scope = LogScope(SINK.with(|slot| slot.replace(Some(Rc::new(log)))));
    work()
}

fn report(timing: RegistryWriteTiming) {
    // The raw owner ring is for contention. Fast writes need no filesystem IO.
    if timing.acquire < Duration::from_millis(10)
        && timing.hold < Duration::from_millis(10)
        && timing.commit < Duration::from_millis(10)
        && !matches!(timing.outcome, "acquire_failed" | "commit_failed")
    {
        return;
    }
    if let Some(sink) = SINK.with(|slot| slot.borrow().clone()) {
        sink(timing);
    }
}

pub(super) struct RegistryWrite<'connection> {
    transaction: Option<Transaction<'connection>>,
    site: &'static str,
    acquired: Instant,
    acquire: Duration,
}

impl<'connection> RegistryWrite<'connection> {
    pub(super) fn begin(
        connection: &'connection mut Connection,
        site: &'static str,
    ) -> rusqlite::Result<Self> {
        let started = Instant::now();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate);
        let acquired = Instant::now();
        let acquire = acquired - started;
        match transaction {
            Ok(transaction) => Ok(Self {
                transaction: Some(transaction),
                site,
                acquired,
                acquire,
            }),
            Err(error) => {
                report(RegistryWriteTiming {
                    site,
                    acquire,
                    hold: Duration::ZERO,
                    commit: Duration::ZERO,
                    outcome: "acquire_failed",
                });
                Err(error)
            }
        }
    }

    pub(super) fn commit(mut self) -> rusqlite::Result<()> {
        let committing = Instant::now();
        let result = self
            .transaction
            .take()
            .expect("active registry transaction")
            .commit();
        report(RegistryWriteTiming {
            site: self.site,
            acquire: self.acquire,
            hold: committing - self.acquired,
            commit: committing.elapsed(),
            outcome: if result.is_ok() {
                "committed"
            } else {
                "commit_failed"
            },
        });
        result
    }
}

impl<'connection> Deref for RegistryWrite<'connection> {
    type Target = Transaction<'connection>;

    fn deref(&self) -> &Self::Target {
        self.transaction
            .as_ref()
            .expect("active registry transaction")
    }
}

impl Drop for RegistryWrite<'_> {
    fn drop(&mut self) {
        if let Some(transaction) = self.transaction.take() {
            let hold = self.acquired.elapsed();
            drop(transaction);
            report(RegistryWriteTiming {
                site: self.site,
                acquire: self.acquire,
                hold,
                commit: Duration::ZERO,
                outcome: "rolled_back",
            });
        }
    }
}

// SPDX-License-Identifier: Apache-2.0
//! The bounds of the service's stop and upgrade stages, and the wait that
//! `airk service stop|restart` and the setup drain give a stopping service
//! (L2 gap M3, service_runtime CONTRACT.md "Stop and upgrade wait").
use std::time::Duration;

/// Open connection handlers, after ingress stops.
pub(super) const CONNECTION_DRAIN: Duration = Duration::from_secs(10);
/// The last save of the counts of agent calls. A crash loses the same calls.
pub(super) const USAGE_SAVE: Duration = Duration::from_secs(3);
/// Revoking the ended window and agent grants in the selection owner.
pub(super) const SELECTION_REVOKE: Duration = Duration::from_secs(5);

/// The supervisor's owner stop, owned by airk-supervisor
/// (`project_supervisor.rs`): an in-process owner gets `OWNER_STOP_GRACE`
/// (10 s), then `IN_PROCESS_DRAIN` (20 s), then is quarantined, all owners in
/// parallel. Child-process owners exist only in that crate's tests. Recorded
/// here because the supervisor does not export the figure; the follow-up is
/// for it to export one constant this module reads.
#[cfg(test)]
pub(super) const OWNER_STOP: Duration = Duration::from_secs(30);
/// The supervisor actor's turn (`recv_timeout`, 250 ms) before it sees the
/// service drop it, and its stopping-owner poll period (100 ms).
#[cfg(test)]
pub(super) const ACTOR_NOTICE: Duration = Duration::from_millis(250);
#[cfg(test)]
pub(super) const OWNER_POLL: Duration = Duration::from_millis(100);

#[cfg(test)]
mod tests {
    use super::*;

    /// A clock the model advances; it never sleeps.
    struct Clock(Duration);
    impl Clock {
        fn wait(&mut self, bound: Duration) {
            self.0 += bound;
        }
        /// Poll every `period` until `done` holds.
        fn poll(&mut self, period: Duration, done: impl Fn(Duration) -> bool) {
            while !done(self.0) {
                self.0 += period;
            }
        }
    }

    /// The service's stop in its source order (`service_runtime.rs`, after
    /// the main loop), with every stage at its bound.
    fn worst_case_stop() -> Duration {
        let mut clock = Clock(Duration::ZERO);
        clock.wait(CONNECTION_DRAIN);
        clock.wait(USAGE_SAVE);
        clock.wait(SELECTION_REVOKE);
        // Dropping the state drops the supervisor: its actor notices on its
        // next turn and asks every in-process owner to stop at once.
        clock.wait(ACTOR_NOTICE);
        let requested = clock.0;
        clock.poll(OWNER_POLL, |now| now >= requested + OWNER_STOP);
        clock.0
    }

    #[test]
    fn service_stop_wait_covers_the_native_drain_and_owner_join() {
        let worst = worst_case_stop();
        assert_eq!(worst, Duration::from_millis(48_250));
        // Both waiters now wait for the stop's bound with margin.
        let margin = Duration::from_secs(20);
        assert!(crate::setup_role::effects::EXIT >= worst + margin);
        assert!(airkctl::lifecycle::EXIT >= worst + margin);
        assert_eq!(crate::setup_role::effects::EXIT, airkctl::lifecycle::EXIT);
    }
}

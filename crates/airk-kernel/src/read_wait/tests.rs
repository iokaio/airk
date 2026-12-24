// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::cell::Cell;

fn busy() -> anyhow::Error {
    anyhow::Error::new(std::fs::TryLockError::WouldBlock).context("manifest")
}

/// A clock that only the pauses move.
struct Clock {
    start: Instant,
    paused: Cell<Duration>,
}
impl Clock {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            paused: Cell::default(),
        }
    }
    /// The result, the number of tries and the time spent in pauses.
    fn run<T>(
        &self,
        step: impl Fn(u32) -> Result<T>,
        waits: impl Fn(Instant) -> bool,
    ) -> (Result<T>, u32, Duration) {
        let tries = Cell::new(0);
        let result = while_busy(
            || {
                tries.set(tries.get() + 1);
                step(tries.get())
            },
            waits,
            || self.start + self.paused.get(),
            |pause| self.paused.set(self.paused.get() + pause),
        );
        (result, tries.get(), self.paused.get())
    }
}

#[test]
fn a_busy_step_is_repeated_until_it_is_free() {
    let (result, tries, paused) =
        Clock::new().run(|n| if n < 4 { Err(busy()) } else { Ok(n) }, |_| true);
    assert_eq!((result.unwrap(), tries, paused), (4, 4, 3 * PAUSE));
}

#[test]
fn a_step_that_stays_busy_ends_after_the_limit_with_its_own_error() {
    let (result, tries, paused) = Clock::new().run(|_| Err::<(), _>(busy()), |_| true);
    assert!(only_busy(&result.unwrap_err()));
    assert_eq!((tries, paused), (51, Duration::from_millis(250)));
}

/// A read with 18 ms left gets three pauses. The fourth would end after its
/// deadline. A pause that lasted longer than asked is the last one.
#[test]
fn a_busy_step_never_waits_past_the_deadline_of_the_read() {
    let clock = Clock::new();
    let deadline = clock.start + Duration::from_millis(18);
    let (result, tries, paused) = clock.run(|_| Err::<(), _>(busy()), |at| at < deadline);
    assert!(result.is_err());
    assert_eq!((tries, paused), (4, Duration::from_millis(15)));

    let start = Instant::now();
    let (tries, late) = (Cell::new(0), Cell::new(Duration::ZERO));
    let result = while_busy(
        || {
            tries.set(tries.get() + 1);
            Err::<(), _>(busy())
        },
        |at| at < start + Duration::from_millis(18),
        || start + late.get(),
        |_| late.set(Duration::from_millis(40)),
    );
    assert!(result.is_err());
    assert_eq!(tries.get(), 1);
}

#[test]
fn a_busy_step_ends_when_the_caller_leaves() {
    let asked = Cell::new(0);
    // The caller leaves during the second pause.
    let (result, tries, paused) = Clock::new().run(
        |_| Err::<(), _>(busy()),
        |_| {
            asked.set(asked.get() + 1);
            asked.get() < 4
        },
    );
    assert!(result.is_err());
    assert_eq!((tries, paused), (2, 2 * PAUSE));
}

#[test]
fn only_a_busy_lock_or_database_is_waited_for() {
    let sqlite = |code| {
        anyhow::Error::new(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(code),
            None,
        ))
    };
    for error in [
        sqlite(rusqlite::ffi::SQLITE_BUSY_RECOVERY),
        sqlite(rusqlite::ffi::SQLITE_LOCKED),
        busy(),
    ] {
        assert!(only_busy(&error), "{error:#}");
    }
    for error in [
        sqlite(rusqlite::ffi::SQLITE_CORRUPT),
        anyhow::Error::new(std::fs::TryLockError::Error(
            std::io::ErrorKind::PermissionDenied.into(),
        )),
        std::io::Error::from(std::io::ErrorKind::WouldBlock).into(),
        anyhow::anyhow!("current index scope"),
    ] {
        let text = format!("{error:#}");
        let error = Cell::new(Some(error));
        let (result, tries, paused) = Clock::new().run(
            |_| Err::<(), _>(error.take().unwrap()),
            |_| panic!("{text}"),
        );
        assert!(result.is_err());
        assert_eq!((tries, paused), (1, Duration::ZERO));
    }
}

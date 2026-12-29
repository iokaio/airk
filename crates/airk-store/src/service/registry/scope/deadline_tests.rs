// SPDX-License-Identifier: Apache-2.0
//! Real SQLite contention with an injected busy-wait clock.
use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

thread_local! {
    static NOW: Cell<Option<Instant>> = const { Cell::new(None) };
    static ON_WAIT: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    static AFTER_OPEN: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

pub(super) fn now() -> Option<Instant> {
    NOW.with(Cell::get)
}

pub(super) fn advance(delay: Duration) -> bool {
    let Some(now) = now() else {
        return false;
    };
    NOW.with(|clock| clock.set(Some(now + delay)));
    if let Some(on_wait) = ON_WAIT.with(|wait| wait.borrow_mut().take()) {
        on_wait();
    }
    true
}

pub(in crate::service::registry) fn after_open() {
    if let Some(after_open) = AFTER_OPEN.with(|hook| hook.borrow_mut().take()) {
        after_open();
    }
}

/// Run `write` in a turn that is over already, for example because a worker took
/// long to leave. `other` holds the registry then, until it is waited for.
pub(in crate::service::registry) fn write_after_the_turn<T>(
    registry: &mut ServiceRegistry,
    other: &Rc<Connection>,
    write: impl FnOnce(&mut ServiceRegistry) -> Result<T>,
) -> Result<T> {
    let clock = Clock::start();
    let released = other.clone();
    let turn = clock.0 + Duration::from_millis(100);
    let result = registry.with_busy_deadline(turn, |registry| {
        assert!(advance(Duration::from_secs(1)));
        other.execute_batch("BEGIN IMMEDIATE;")?;
        ON_WAIT.with(|wait| {
            *wait.borrow_mut() = Some(Box::new(move || {
                released.execute_batch("ROLLBACK;").unwrap();
            }));
        });
        write(registry)
    });
    if !other.is_autocommit() {
        other.execute_batch("ROLLBACK;")?;
    }
    result
}

struct Clock(Instant);

impl Clock {
    fn start() -> Self {
        let start = Instant::now();
        assert!(NOW.with(|clock| clock.replace(Some(start))).is_none());
        Self(start)
    }

    fn elapsed(&self) -> Duration {
        now().unwrap() - self.0
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        NOW.with(|clock| clock.set(None));
        drop(ON_WAIT.with(|hook| hook.borrow_mut().take()));
        drop(AFTER_OPEN.with(|hook| hook.borrow_mut().take()));
    }
}

fn fixture() -> Result<(tempfile::TempDir, Connection, ProjectBinding)> {
    let directory = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(directory.path(), Incarnation::from_bytes([35; 16]))?;
    let project = ProjectRegistration::new(
        "/sample/source".into(),
        "/sample/data".into(),
        "fixture".into(),
    )?;
    registry.register(&project)?;
    drop(registry);
    let writer = Connection::open(directory.path().join("service-1.4.sqlite3"))?;
    Ok((directory, writer, project.binding))
}

#[test]
fn saved_get_after_a_stamp_keeps_the_callers_remaining_deadline() -> Result<()> {
    let (directory, writer, project) = fixture()?;
    let clock = Clock::start();
    let deadline = clock.0 + Duration::from_millis(7);
    let error =
        ServiceRegistry::with_saved_before(directory.path(), Some(deadline), None, |saved| {
            saved.source_scope_stamp(Some(deadline))?;
            writer.execute_batch("BEGIN EXCLUSIVE;")?;
            saved.get(project)
        })
        .unwrap_err();
    assert!(is_read_contention(&error), "{error:#}");
    assert_eq!(clock.elapsed(), Duration::from_millis(7));
    writer.execute_batch("ROLLBACK;")?;
    Ok(())
}

#[test]
fn saved_catalog_queries_stop_for_cancellation_and_keep_the_unbounded_callers_fallback()
-> Result<()> {
    let (directory, writer, _) = fixture()?;
    let writer = Rc::new(writer);
    let released = writer.clone();
    let clock = Clock::start();
    let waiter = SavedReadCancel::default();
    let flag = waiter.flag();
    let error = ServiceRegistry::with_saved_before(
        directory.path(),
        Some(clock.0 + Duration::from_secs(60)),
        Some(flag),
        |saved| {
            writer.execute_batch("BEGIN EXCLUSIVE;")?;
            ON_WAIT.with(|wait| {
                *wait.borrow_mut() = Some(Box::new(move || {
                    released.execute_batch("ROLLBACK;").unwrap();
                    drop(waiter);
                }));
            });
            saved.catalog_state()
        },
    )
    .unwrap_err();
    assert!(is_read_contention(&error), "{error:#}");
    assert_eq!(clock.elapsed(), Duration::from_millis(10));
    let start = clock.elapsed();
    let error = ServiceRegistry::with_saved_before(directory.path(), None, None, |saved| {
        writer.execute_batch("BEGIN EXCLUSIVE;")?;
        saved.catalog_pending_fence()
    })
    .unwrap_err();
    assert!(is_read_contention(&error), "{error:#}");
    assert_eq!(clock.elapsed() - start, Duration::from_secs(2));
    writer.execute_batch("ROLLBACK;")?;
    Ok(())
}

#[test]
fn checkpoint_transaction_uses_the_same_deadline_after_validation() -> Result<()> {
    let (directory, writer, _) = fixture()?;
    let writer = Rc::new(writer);
    let held = writer.clone();
    let clock = Clock::start();
    AFTER_OPEN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            // Model the open consuming all but 7 ms of the five-second observation budget.
            advance(Duration::from_millis(4_993));
            held.execute_batch("BEGIN EXCLUSIVE;").unwrap();
        }));
    });
    let error = super::super::checkpoint::snapshot(directory.path()).unwrap_err();
    assert!(is_read_contention(&error), "{error:#}");
    assert_eq!(clock.elapsed(), Duration::from_secs(5));
    writer.execute_batch("ROLLBACK;")?;
    Ok(())
}

#[test]
fn retained_publication_check_observes_the_five_second_limit() -> Result<()> {
    let (directory, writer, _) = fixture()?;
    let writer = Rc::new(writer);
    let held = writer.clone();
    let clock = Clock::start();
    AFTER_OPEN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            advance(Duration::from_millis(4_993));
            held.execute_batch("BEGIN EXCLUSIVE;").unwrap();
        }));
    });
    let error = super::super::checkpoint::verify_retained_publication_formats(directory.path())
        .unwrap_err();
    assert!(is_read_contention(&error), "{error:#}");
    assert_eq!(clock.elapsed(), Duration::from_secs(5));
    writer.execute_batch("ROLLBACK;")?;
    Ok(())
}

#[test]
fn activation_freshness_never_waits_for_sqlite_and_restores_the_ordinary_policy() -> Result<()> {
    let (directory, writer, project) = fixture()?;
    let registry = ServiceRegistry::open(directory.path(), Incarnation::from_bytes([35; 16]))?;
    writer.execute_batch("BEGIN EXCLUSIVE;")?;
    let clock = Clock::start();

    let error = registry.try_source_freshness(project, 1, None).unwrap_err();
    assert!(is_read_contention(&error), "{error:#}");
    assert_eq!(clock.elapsed(), Duration::ZERO);

    let error = registry.source_freshness(project, 2, None).unwrap_err();
    assert!(is_read_contention(&error), "{error:#}");
    assert_eq!(clock.elapsed(), Duration::from_secs(2));

    writer.execute_batch("ROLLBACK;")?;
    assert_eq!(
        registry
            .try_source_freshness(project, 3, None)?
            .observed_unix_ms,
        3
    );
    Ok(())
}

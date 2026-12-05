// SPDX-License-Identifier: Apache-2.0
//! Deadline admission on an actual plain snapshot.
use super::*;

#[test]
fn request_deadline_follows_the_injected_clock() -> Result<()> {
    let (_temporary, _collection, _registry, _bound, _lease, store, scope) = integrity_fixture()?;
    let clock = crate::current::clock::ManualClock::new();
    let read = store.current_read_with_clock(&scope, clock.clone())?;
    read.query_projection_version()?;
    clock.advance(std::time::Duration::from_secs(119));
    read.query_projection_version()?;
    clock.advance(std::time::Duration::from_secs(1));
    let error = read
        .query_projection_version()
        .expect_err("a reader past its 120 s request deadline must refuse");
    assert!(
        error
            .downcast_ref::<crate::current::CurrentRequestExpired>()
            .is_some(),
        "{error:#}"
    );
    Ok(())
}

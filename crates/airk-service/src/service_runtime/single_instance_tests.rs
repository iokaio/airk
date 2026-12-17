// SPDX-License-Identifier: Apache-2.0
use super::*;
use anyhow::Context;

#[test]
fn a_second_service_start_is_refused_typed_while_the_lease_is_held() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("control");
    std::fs::create_dir(&root)?;
    let running = acquire_single_instance(&root)?;
    let refused = acquire_single_instance(&root)
        .err()
        .context("a second service must not acquire the held lease")?;
    let message = format!("{refused:#}");
    assert!(message.starts_with("service_already_running:"), "{message}");
    // Releasing the one owner lets the next start take the same lease.
    drop(running);
    acquire_single_instance(&root)?;
    Ok(())
}

#[test]
fn scheduled_login_exits_successfully_when_the_resident_owns_the_lease() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("control");
    std::fs::create_dir(&root)?;
    let resident = acquire_single_instance(&root)?;
    login_start_result(acquire_single_instance(&root).map(drop))?;
    assert!(
        acquire_single_instance(&root).is_err(),
        "login did not take the lease"
    );
    drop(resident);
    login_start_result(acquire_single_instance(&root).map(drop))?;
    let other = anyhow::anyhow!("role_admission_refused");
    assert_eq!(
        login_start_result(Err(other)).unwrap_err().to_string(),
        "role_admission_refused"
    );
    Ok(())
}

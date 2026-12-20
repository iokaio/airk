// SPDX-License-Identifier: Apache-2.0
use super::*;

fn identity(n: u8) -> WorkerIdentity {
    WorkerIdentity {
        service: Incarnation::from_bytes([1; 16]),
        worker: Incarnation::from_bytes([n; 16]),
        project: airk_core::service::ProjectBinding::from_bytes([n; 32]),
        fencing_generation: 1,
    }
}

#[test]
fn exit_requires_actual_reap_of_the_exact_worker() -> Result<()> {
    let mut drains = WorkerResourceDrains::default();
    let worker = identity(1);
    drains.reserve_identity(worker)?;
    let mut foreign = worker;
    foreign.fencing_generation += 1;
    assert!(drains.child_reaped(foreign).is_err());
    assert!(!drains.ready(worker)?);
    assert!(drains.mark_released(worker).is_err());
    assert!(drains.remove_completed(worker).is_err());
    drains.child_reaped(worker)?;
    assert!(drains.ready(worker)?);
    drains.mark_released(worker)?;
    drains.remove_completed(worker)?;
    assert!(drains.is_empty());
    Ok(())
}

#[test]
fn bounded_owner_refusal_preserves_existing_obligations() -> Result<()> {
    let mut drains = WorkerResourceDrains::default();
    for n in 0..128 {
        drains.reserve_identity(identity(n))?;
    }
    assert!(drains.reserve_identity(identity(128)).is_err());
    assert_eq!(drains.identities().len(), 128);
    assert!(!drains.ready(identity(0))?);
    Ok(())
}

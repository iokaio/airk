// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn durable_recovery_fence_is_closed_in_memory_and_external_removal_does_not_reopen_it() -> Result<()>
{
    let owner = airk_host::test_support::tempdir()?;
    let control = owner.path().canonicalize()?;
    let operation = Incarnation::from_bytes([7; 16]);
    arm_recovery(&control, operation, Sha256Digest::from_bytes([3; 32]))?;
    let coordinator = Arc::new(Coordinator::new(&control, Instant::now())?);
    assert!(coordinator.admission_closed()?);
    assert!(coordinator.admit().is_err());
    assert_eq!(coordinator.active.load(Ordering::Acquire), 0);
    assert!(settle(&control, Incarnation::from_bytes([8; 16])).is_err());
    assert!(coordinator.admission_closed()?);
    let saved = fence(&control)?.context("fence absent")?;
    assert!(saved.service_instance.is_none()); // No fabricated predecessor identity.
    assert!(saved.origin == FenceOrigin::InstallerAfterVerifiedExit);
    settle(&control, operation)?;
    // Only the validated private native Release transition may reopen memory.
    assert!(coordinator.admission_closed()?);
    assert!(coordinator.admit().is_err());
    assert_eq!(coordinator.active.load(Ordering::Acquire), 0);
    Ok(())
}

#[test]
fn memory_quiescence_retains_previously_accepted_request_charge() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let coordinator = Arc::new(Coordinator::new(owner.path(), Instant::now())?);
    let accepted = coordinator.admit()?;
    coordinator.closed.store(true, Ordering::Release);
    assert!(coordinator.admit().is_err());
    assert_eq!(coordinator.active.load(Ordering::Acquire), 1);
    drop(accepted);
    assert_eq!(coordinator.active.load(Ordering::Acquire), 0);
    Ok(())
}

/// What was admitted before the decision to end prevents it, and nothing is
/// admitted after it.
#[test]
fn the_decision_to_end_and_an_admission_exclude_each_other() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let coordinator = Arc::new(Coordinator::new(owner.path(), Instant::now())?);
    let idle = |owner: &Coordinator| owner.active_requests() + owner.open_connections() == 0;
    let request = coordinator.admit()?;
    assert!(!coordinator.end_when(|| idle(&coordinator)));
    let connection = coordinator.connect()?;
    drop(request);
    assert!(!coordinator.end_when(|| idle(&coordinator)));
    // An admission that comes while the service decides waits for the decision.
    let (asked, waits) = std::sync::mpsc::channel();
    drop(connection);
    let late = std::thread::scope(|scope| {
        let mut late = None;
        assert!(coordinator.end_when(|| {
            let coordinator = &coordinator;
            late = Some(scope.spawn(move || {
                asked.send(()).unwrap();
                (coordinator.connect().is_ok(), coordinator.admit().is_ok())
            }));
            waits.recv().unwrap();
            idle(coordinator)
        }));
        late.unwrap().join().unwrap()
    });
    assert_eq!(late, (false, false));
    assert_eq!(coordinator.active_requests(), 0);
    assert_eq!(coordinator.open_connections(), 0);
    Ok(())
}

/// A prepared update closes the admission of requests and not of connections,
/// whose requests are then refused with their reason.
#[test]
fn a_prepared_update_still_lets_a_client_learn_why() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let coordinator = Arc::new(Coordinator::new(owner.path(), Instant::now())?);
    coordinator.closed.store(true, Ordering::Release);
    assert!(coordinator.connect().is_ok());
    assert!(coordinator.admit().is_err());
    Ok(())
}

#[test]
fn immutable_packet_reconciliation_preserves_changed_bytes() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let control = owner.path().canonicalize()?;
    let name = packet_name(Incarnation::from_bytes([4; 16]));
    immutable(&control, &name, b"original complete captured packet")?;
    immutable(&control, &name, b"original complete captured packet")?;
    assert!(immutable(&control, &name, b"changed state").is_err());
    assert_eq!(
        bytes(&control.join(name), MAX_PACKET)?,
        b"original complete captured packet"
    );
    Ok(())
}

#[test]
fn an_expired_prepare_only_reopens_the_verified_predecessor() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let control = owner.path().canonicalize()?;
    let saved = Fence {
        schema: 1,
        control: control.clone(),
        operation_id: Incarnation::from_bytes([5; 16]),
        service_instance: Some(Incarnation::from_bytes([6; 16])),
        origin: FenceOrigin::RunningService,
        execution_sha256: Sha256Digest::from_bytes([7; 32]),
        candidate_execution_sha256: Sha256Digest::from_bytes([8; 32]),
    };
    let original = || Ok(saved.execution_sha256.to_string());
    immutable(&control, FENCE, &serde_json::to_vec(&saved)?)?;
    recover_expired_predecessor(&control, SystemTime::now(), original)?;
    assert!(fence(&control)?.is_some());

    let later = SystemTime::now() + RUNNING_FENCE_LIMIT + Duration::from_secs(1);
    recover_expired_predecessor(&control, later, || {
        Ok(saved.candidate_execution_sha256.to_string())
    })?;
    let started = Instant::now();
    let successor = Arc::new(Coordinator::new(&control, started)?);
    let candidate = saved.candidate_execution_sha256.to_string();
    assert_eq!(successor.expire_fence(&candidate, started, later)?, None);
    assert_eq!(
        successor.expire_fence(&candidate, started + RECOVERY_FENCE_LIMIT, later)?,
        Some(false)
    );
    assert!(successor.admit().is_err());
    assert!(fence(&control)?.is_some());

    let predecessor = Arc::new(Coordinator::new(&control, Instant::now())?);
    assert_eq!(
        predecessor.expire_fence(&saved.execution_sha256.to_string(), Instant::now(), later)?,
        Some(true)
    );
    assert!(predecessor.connect().is_err());
    assert!(fence(&control)?.is_none());
    assert!(
        Arc::new(Coordinator::new(&control, Instant::now())?)
            .admit()
            .is_ok()
    );

    immutable(&control, FENCE, &serde_json::to_vec(&saved)?)?;
    recover_expired_predecessor(&control, later, original)?;
    assert!(fence(&control)?.is_none());
    Ok(())
}

#[test]
fn an_installer_fence_limits_each_resident_without_releasing_recovery() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let control = owner.path().canonicalize()?;
    let operation = Incarnation::from_bytes([7; 16]);
    let execution = Sha256Digest::from_bytes([3; 32]);
    arm_recovery(&control, operation, execution)?;
    let execution = execution.to_string();
    let old_fence = SystemTime::now() + RECOVERY_FENCE_LIMIT * 2;
    let mut started = Instant::now();
    for _ in 0..2 {
        let resident = Arc::new(Coordinator::new(&control, started)?);
        let end = started + RECOVERY_FENCE_LIMIT;
        assert_eq!(
            resident.expire_fence(&execution, end - Duration::from_secs(1), old_fence)?,
            None
        );
        assert!(resident.admit().is_err());
        assert_eq!(
            resident.expire_fence(&execution, end, old_fence)?,
            Some(false)
        );
        assert!(resident.connect().is_err());
        assert_eq!(
            fence(&control)?
                .context("installer fence was removed")?
                .operation_id,
            operation
        );
        started = end;
    }
    Ok(())
}

#[test]
fn release_before_the_deadline_cancels_the_expiry_for_either_origin() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let control = owner.path().canonicalize()?;
    let operation = Incarnation::from_bytes([7; 16]);
    let instance = Incarnation::from_bytes([9; 16]);
    let execution = Sha256Digest::from_bytes([3; 32]);
    let started = Instant::now();
    let wall = SystemTime::now();
    for origin in [
        FenceOrigin::InstallerAfterVerifiedExit,
        FenceOrigin::RunningService,
    ] {
        match origin {
            FenceOrigin::InstallerAfterVerifiedExit => {
                arm_recovery(&control, operation, execution)?
            }
            FenceOrigin::RunningService => {
                let saved = Fence {
                    schema: 1,
                    control: control.clone(),
                    operation_id: operation,
                    service_instance: Some(Incarnation::from_bytes([5; 16])),
                    origin,
                    execution_sha256: Sha256Digest::from_bytes([4; 32]),
                    candidate_execution_sha256: execution,
                };
                immutable(&control, FENCE, &serde_json::to_vec(&saved)?)?;
            }
        }
        let resident = Arc::new(Coordinator::new(&control, started)?);
        let execution = execution.to_string();
        assert_eq!(
            resident.expire_fence(&execution, started + Duration::from_secs(100), wall)?,
            None
        );
        assert!(
            resident
                .release_verified(instance, operation, || anyhow::bail!("installer refused"))
                .is_err()
        );
        assert!(resident.admit().is_err());
        resident.release_verified(instance, operation, || Ok(()))?;
        assert_eq!(
            resident.expire_fence(&execution, started + RECOVERY_FENCE_LIMIT, wall)?,
            None
        );
        assert!(fence(&control)?.is_none());
        assert!(resident.admit().is_ok());
    }
    Ok(())
}

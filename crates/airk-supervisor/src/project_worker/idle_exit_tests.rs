// SPDX-License-Identifier: Apache-2.0

use super::*;
use airk_core::service::{JobKind, ProjectBinding, QueryAllowance};
use airk_kernel::service_broker::BrokerLimits;

#[test]
fn an_owner_is_idle_only_after_connections_grants_work_and_results_have_settled() -> Result<()> {
    let now = Instant::now();
    let identity = WorkerIdentity {
        service: airk_core::identity::Incarnation::from_bytes([31; 16]),
        worker: airk_core::identity::Incarnation::from_bytes([32; 16]),
        project: ProjectBinding::from_bytes([33; 32]),
        fencing_generation: 1,
    };
    let caller = identity.worker;
    let mut policy = Broker::new(identity.service, BrokerLimits::service())?;
    policy.register(
        identity,
        QueryAllowance {
            concurrent_queries: 2,
            response_bytes: 2 * MAX_FRAME_BYTES,
        },
        now,
        Duration::from_secs(60),
    )?;
    let broker = Mutex::new(policy);
    let status = Mutex::new(WorkState::default());
    let idle = |connections, busy, maintenance, fenced| {
        idle_for_retirement(
            connections,
            busy,
            maintenance,
            fenced,
            &status,
            &broker,
            now,
        )
    };
    assert!(idle(0, false, false, false));
    assert!(!idle(1, false, false, false), "open idle connection");
    assert!(!idle(0, true, false, false), "running job");
    assert!(!idle(0, false, true, false), "waiting maintenance");
    assert!(!idle(0, false, false, true), "sealed owner");

    let grant = broker
        .lock()
        .unwrap()
        .issue(identity, caller, now, Duration::from_secs(15))?;
    assert!(!idle(0, false, false, false), "unredeemed grant");
    let (session, query) = {
        let mut broker = broker.lock().unwrap();
        let session = broker.redeem(&grant, identity, caller, now, Duration::from_secs(60))?;
        let query = broker.begin_query(identity, session, MAX_FRAME_BYTES, now)?;
        (session, query)
    };
    assert!(
        !idle(0, false, false, false),
        "query lease without an open pipe"
    );
    {
        let mut broker = broker.lock().unwrap();
        broker.finish_query(identity, query)?;
        broker.disconnect(identity, session, now)?;
    }
    assert!(idle(0, false, false, false));

    status.lock().unwrap().active = Some(identity.worker);
    assert!(!idle(0, false, false, false), "uncollected active work");
    {
        let mut status = status.lock().unwrap();
        status.active = None;
        status.finished = Some(identity.worker);
        status.result_pending = true;
    }
    assert!(!idle(0, false, false, false), "uncollected finished work");
    let Reply::WorkStatus { observation } = work_status_reply(&mut status.lock().unwrap(), None)
    else {
        anyhow::bail!("missing work observation");
    };
    assert_eq!(observation.finished, Some(identity.worker));
    assert!(idle(0, false, false, false));
    Ok(())
}

#[test]
fn a_saved_job_added_during_an_offer_prevents_retirement() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("runtime");
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    local_ipc::prepare_root(&root)?;
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&data)?;
    let service = airk_kernel::service_broker::new_instance_id()?;
    let mut registry = ServiceRegistry::open(&root, service)?;
    airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
    let registration = airk_kernel::service_projects::registration(&source, &data, "pending")?;
    registry.register(&registration)?;

    let deadline = || Instant::now() + Duration::from_secs(2);
    assert!(no_saved_work_before(
        &root,
        registration.binding,
        deadline()
    ));
    let idle = crate::resident_idle::ResidentIdle::default();
    let read = crate::resident_idle::ResidentRead::new(Duration::from_secs(5));
    idle.publish(Some(Instant::now()));
    assert!(idle.offer(read.demand()));
    registry.enqueue_internal(registration.binding, service, JobKind::Index, service)?;
    assert!(!idle.consider(|| no_saved_work_before(&root, registration.binding, deadline())));
    assert!(idle.reuse());
    Ok(())
}

#[test]
fn activation_leaves_waiting_work_to_the_periodic_sample() {
    use airk_core::index_freshness::{AttemptOutcome, SourceAttempt, WatchEvidence};

    let mut sample = SourceObservation {
        observed_unix_ms: 1,
        watch: WatchEvidence::Off,
        configuration_epoch: 0,
        reading: None,
        pending: true,
        paused: false,
        active: None,
        attempt: None,
    };
    assert!(!useful_activation_sample(&sample));
    sample.pending = false;
    assert!(useful_activation_sample(&sample));
    for outcome in [
        AttemptOutcome::Failed,
        AttemptOutcome::Canceled,
        AttemptOutcome::Succeeded,
    ] {
        sample.attempt = Some(SourceAttempt {
            job: None,
            attempt: None,
            outcome,
            publication: None,
            failure: None,
        });
        sample.pending = true;
        assert!(!useful_activation_sample(&sample), "{outcome:?}");
        sample.pending = false;
        assert!(useful_activation_sample(&sample));
    }
}

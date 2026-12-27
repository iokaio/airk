// SPDX-License-Identifier: Apache-2.0

use super::super::*;
use airk_kernel::service_resources::Resources;

#[test]
fn retries_share_the_waiting_folder_and_abandoned_reads_lose_priority() {
    let mut pressure = Pressure::default();
    let older = ProjectBinding::from_bytes([2; 32]);
    let younger = ProjectBinding::from_bytes([1; 32]);
    let one = ResidentRead::new(Duration::from_secs(30));
    let two = ResidentRead::new(Duration::from_secs(30));
    let three = ResidentRead::new(Duration::from_secs(30));
    let now = Instant::now();
    pressure.wait(older, &one.demand(), now);
    pressure.wait(older, &one.demand(), now);
    pressure.wait(younger, &two.demand(), now);
    pressure.wait(older, &three.demand(), now);
    assert!(!pressure.holds_place(older, 1));
    assert!(pressure.holds_place(younger, 1));
    assert!(!pressure.holds_place(younger, 2));
    assert!(!pressure.holds_place(ProjectBinding::from_bytes([3; 32]), 3));
    drop(one);
    pressure.prune(now);
    assert!(!pressure.holds_place(older, 1));
    drop(three);
    pressure.prune(now);
    assert!(!pressure.holds_place(younger, 1));
    two.demand().withdraw();
    pressure.prune(now);
    assert!(!pressure.holds_place(older, 1));

    pressure.wait(younger, &two.demand(), now);
    assert!(pressure.holds_place(older, 1));
    pressure.prune(now + super::WAITING_TURN);
    assert!(!pressure.holds_place(older, 1));
}

#[test]
fn resident_waiting_turn_ends_at_restart_backoff() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("runtime");
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    local_ipc::prepare_root(&root)?;
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&data)?;
    let instance = new_instance_id()?;
    let registry = ServiceRegistry::open(&root, instance)?;
    airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
    let registration = airk_kernel::service_projects::registration(&source, &data, "backoff")?;
    let folder = registration.binding;
    let other = ProjectBinding::from_bytes([70; 32]);
    let now = Instant::now();
    let read = ResidentRead::new(Duration::from_secs(5));
    let demand = read.demand();
    let mut pressure = Pressure::default();
    pressure.wait(folder, &demand, now);
    assert!(pressure.holds_place(other, 1));
    let mut backoff = BTreeMap::new();
    wait_uncharged(&mut backoff, folder, now);
    let mut resources = Resources::new(Default::default(), 8, Some(16 << 30))?;
    let (log, _guard) = airk_host::service_logs::Log::start(root.clone(), instance);
    let policy = Mutex::new(Broker::new(
        instance,
        airk_kernel::service_broker::BrokerLimits::service(),
    )?);
    let refused = start_worker(
        &mut BTreeMap::new(),
        WorkerOwnerContext {
            root: &root,
            instance,
            gate: None,
            hooks: crate::runtime_metadata::project_worker_hooks(),
        },
        registration,
        false,
        &mut backoff,
        WorkerAdmission {
            log: &log,
            policy: &policy,
            resources: &mut resources,
            drains: &mut WorkerResourceDrains::default(),
            pressure: &mut pressure,
            demand: Some(&demand),
        },
    )
    .expect_err("the fixture already has a restart wait");
    assert!(matches!(
        refused.downcast_ref(),
        Some(ConnectionSetupPending::RestartBackoff)
    ));
    assert!(!pressure.holds_place(other, 1));
    Ok(())
}

#[test]
fn a_place_freed_by_another_owner_withdraws_the_provisional_exit() -> Result<()> {
    let directory = airk_host::test_support::tempdir()?;
    let root = directory.path().join("runtime");
    let source = directory.path().join("source");
    let data = directory.path().join("data");
    local_ipc::prepare_root(&root)?;
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&data)?;
    std::fs::write(source.join("note.md"), "# A third folder\n")?;
    let instance = new_instance_id()?;
    let mut registry = ServiceRegistry::open(&root, instance)?;
    airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
    let registration = airk_kernel::service_projects::registration(&source, &data, "third")?;
    registry.register(&registration)?;
    let kernel = airk_kernel::Kernel::open_service_collection(&source, Some(data), "third")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    drop(kernel);

    let identity = |byte| WorkerIdentity {
        service: instance,
        worker: Incarnation::from_bytes([byte; 16]),
        project: ProjectBinding::from_bytes([byte; 32]),
        fencing_generation: 1,
    };
    let idle = identity(71);
    let leaving = identity(72);
    let mut workers = BTreeMap::new();
    let idle_scope = crate::worker_scope::WorkerScope::new();
    let (owner, idle_release) =
        super::super::tests::held_thread_owner(&root, idle, idle_scope.clone())?;
    let (other, other_release) = super::super::tests::held_thread_owner(
        &root,
        leaving,
        crate::worker_scope::WorkerScope::new(),
    )?;
    workers.extend([(idle.project, owner), (leaving.project, other)]);
    idle_scope.idle.publish(Some(Instant::now()));

    let (log, _guard) = airk_host::service_logs::Log::start(root.clone(), instance);
    let policy = Mutex::new(Broker::new(
        instance,
        airk_kernel::service_broker::BrokerLimits::service(),
    )?);
    let mut resources = Resources::new(
        airk_core::service_resources::ResourceConfiguration {
            memory_bytes: Some(2 << 30),
            ..Default::default()
        },
        8,
        Some(16 << 30),
    )?;
    let allowance = QueryAllowance {
        concurrent_queries: 1,
        response_bytes: MAX_FRAME_BYTES,
    };
    for resident in [idle, leaving] {
        policy.lock().unwrap().register(
            resident,
            allowance,
            Instant::now(),
            Duration::from_secs(60),
        )?;
        resources.resident_started(resident)?;
    }
    assert!(!resources.may_start_resident());

    let waiting = registration.binding;
    let read = ResidentRead::new(Duration::from_secs(10));
    let demand = read.demand();
    let mut pressure = Pressure::default();
    let refused = start_worker(
        &mut workers,
        WorkerOwnerContext {
            root: &root,
            instance,
            gate: None,
            hooks: crate::runtime_metadata::project_worker_hooks(),
        },
        registration.clone(),
        false,
        &mut BTreeMap::new(),
        WorkerAdmission {
            log: &log,
            policy: &policy,
            resources: &mut resources,
            drains: &mut WorkerResourceDrains::default(),
            pressure: &mut pressure,
            demand: None,
        },
    )
    .expect_err("a background start may not displace a resident");
    assert!(matches!(
        refused.downcast_ref(),
        Some(ConnectionSetupPending::ResidentCap { .. })
    ));
    assert!(!idle_scope.idle.has_offer_or_exit());
    let now = Instant::now();
    pressure.wait(waiting, &demand, now);
    assert!(pressure.ask_for_exit(&workers, &resources, &registry, now));
    assert!(idle_scope.idle.has_offer_or_exit());

    other_release.send(())?;
    let owner = workers
        .get_mut(&leaving.project)
        .context("second owner missing")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while owner.child.try_wait()?.is_none() {
        ensure!(Instant::now() < deadline, "ordinary owner did not exit");
        std::thread::yield_now();
    }
    let context = || WorkerOwnerContext {
        root: &root,
        instance,
        gate: None,
        hooks: crate::runtime_metadata::project_worker_hooks(),
    };
    let mut drains = WorkerResourceDrains::default();
    begin_worker_exit(&mut workers, leaving.project, &mut drains)?;
    poll_worker_exits(&mut drains, &mut resources, &policy, context())?;
    assert!(resources.may_start_resident());
    start_worker(
        &mut workers,
        context(),
        registration,
        false,
        &mut BTreeMap::new(),
        WorkerAdmission {
            log: &log,
            policy: &policy,
            resources: &mut resources,
            drains: &mut drains,
            pressure: &mut pressure,
            demand: Some(&demand),
        },
    )?;

    assert!(
        !idle_scope.idle.consider(|| true),
        "the idle owner still had an offer after admission"
    );
    assert!(!pressure.exit_pending());
    assert_eq!(workers[&idle.project].identity, Some(idle));
    assert_eq!(resources.snapshot().resident_workers, 2);
    idle_release.send(())?;
    Ok(())
}

#[test]
fn resident_memory_wait_offers_only_idle_owners_and_tracks_the_exact_charge() -> Result<()> {
    use airk_core::service_resources::{ResourceConfiguration, WaitReason};

    let directory = airk_host::test_support::tempdir()?;
    let root = directory.path().join("runtime");
    local_ipc::prepare_root(&root)?;
    let instance = new_instance_id()?;
    let registry = ServiceRegistry::open(&root, instance)?;
    let mut workers = BTreeMap::new();
    let mut releases = Vec::new();
    let mut ids = Vec::new();
    let mut resources = Resources::new(
        ResourceConfiguration {
            memory_bytes: Some(3 << 30),
            ..Default::default()
        },
        8,
        Some(16 << 30),
    )?;
    let policy = Mutex::new(Broker::new(
        instance,
        airk_kernel::service_broker::BrokerLimits::service(),
    )?);
    let allowance = QueryAllowance {
        concurrent_queries: 1,
        response_bytes: MAX_FRAME_BYTES,
    };
    let now = Instant::now();
    for byte in [61, 62] {
        let identity = WorkerIdentity {
            service: instance,
            worker: Incarnation::from_bytes([byte; 16]),
            project: ProjectBinding::from_bytes([byte; 32]),
            fencing_generation: 1,
        };
        let scope = crate::worker_scope::WorkerScope::new();
        let (worker, release) =
            super::super::tests::held_thread_owner(&root, identity, scope.clone())?;
        workers.insert(identity.project, worker);
        releases.push((scope, release));
        ids.push(identity);
        policy
            .lock()
            .unwrap()
            .register(identity, allowance, now, Duration::from_secs(60))?;
        resources.resident_started(identity)?;
    }

    let limit = resources.snapshot().memory_limit_bytes;
    // The first native exit returns its reservation, but the RSS sample still
    // leaves less than 512 MiB for the requested owner.
    resources.observe(Some(limit - (256 << 20)), Some(8 << 30), true);
    assert_eq!(
        resources.resident_wait_reason(),
        Some(WaitReason::MemoryBudget)
    );
    let waiting = ProjectBinding::from_bytes([63; 32]);
    let read = ResidentRead::new(Duration::from_secs(5));
    let demand = read.demand();
    let mut pressure = Pressure::default();
    pressure.wait(waiting, &demand, now);
    // Both owners are still serving queries, so neither published an idle sample.
    assert!(!pressure.ask_for_exit(&workers, &resources, &registry, now));
    assert!(!pressure.exit_pending());

    let mut drains = WorkerResourceDrains::default();
    let context = || WorkerOwnerContext {
        root: &root,
        instance,
        gate: None,
        hooks: crate::runtime_metadata::project_worker_hooks(),
    };
    for (at, (scope, release)) in releases.into_iter().enumerate() {
        let identity = ids[at];
        scope.idle.publish(Some(now));
        assert!(pressure.ask_for_exit(&workers, &resources, &registry, now));
        assert!(scope.idle.consider(|| true));

        // A job queued after the owner agreed must be left queued for its
        // replacement instead of giving the retiring generation a grant.
        let job = airk_core::identity::Sha256Digest::from_bytes([64; 32]);
        resources.pending(
            identity.project,
            job,
            airk_core::service::JobKind::Index,
            now,
        )?;
        stop_idle_exits(&mut workers, &mut drains, &mut resources);
        assert!(!workers.contains_key(&identity.project));
        assert!(stopping_project(identity.project));
        assert_eq!(resources.snapshot().resident_workers, 2 - at);
        resources.observe(Some(0), Some(8 << 30), true);
        assert!(resources.next(now)?.is_none());
        assert!(resources.running(identity.project).is_none());
        resources.observe(Some(limit - (256 << 20)), Some(8 << 30), true);
        pressure.observe_exit(&workers, &drains);
        assert!(pressure.exit_pending());
        assert_eq!(pressure.poll_delay(now), Duration::from_millis(25));
        assert_eq!(
            pressure.poll_delay(now + super::FAST_EXIT_POLL),
            Duration::from_millis(250)
        );

        release.send(())?;
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let observed = poll_stopping_owners(&mut drains, Instant::now());
            if !observed.is_empty() {
                assert_eq!(
                    observed,
                    vec![StopEvent::Reaped {
                        project: identity.project,
                        quarantined: None
                    }]
                );
                break;
            }
            ensure!(Instant::now() < end, "paused worker did not leave");
            std::thread::yield_now();
        }
        pressure.observe_exit(&workers, &drains);
        assert!(
            pressure.exit_pending(),
            "physical exit alone has not released the charge"
        );
        poll_worker_exits(&mut drains, &mut resources, &policy, context())?;
        pressure.observe_exit(&workers, &drains);
        assert!(!pressure.exit_pending());
        assert_eq!(
            resources.resident_wait_reason(),
            Some(WaitReason::MemoryBudget)
        );
    }
    resources.observe(Some(limit - (1024 << 20)), Some(8 << 30), true);
    assert!(resources.may_start_resident());
    Ok(())
}

/// A departed owner left a job running, and the present one has yet to settle it.
/// No grant names that job. The owner is asked to leave only afterwards.
#[test]
fn an_owner_with_an_unsettled_running_job_is_not_asked_to_leave() -> Result<()> {
    use airk_core::service::{JobKind, JobOutcome, ProjectRegistration};
    let directory = airk_host::test_support::tempdir()?;
    let root = directory.path().join("runtime");
    local_ipc::prepare_root(&root)?;
    let service = new_instance_id()?;
    let mut registry = ServiceRegistry::open(&root, service)?;
    let folder = ProjectRegistration::new("/folder".into(), "/data".into(), "folder".into())?;
    let project = folder.binding;
    registry.register(&folder)?;
    let job = registry.enqueue_internal(project, service, JobKind::Index, service)?;
    let mut lease = ProjectLease::acquire(&root, project)?;
    registry.admit_worker(&mut lease)?;

    let identity = WorkerIdentity {
        service,
        worker: new_instance_id()?,
        project,
        fencing_generation: 1,
    };
    let scope = crate::worker_scope::WorkerScope::new();
    let mut workers = BTreeMap::new();
    // This test holds the lease of the folder itself, to settle the job.
    let elsewhere = directory.path().join("elsewhere");
    local_ipc::prepare_root(&elsewhere)?;
    let (worker, release) =
        super::super::tests::held_thread_owner(&elsewhere, identity, scope.clone())?;
    workers.insert(project, worker);
    let resources = Resources::new(Default::default(), 8, Some(16 << 30))?;
    let now = Instant::now();
    scope.idle.publish(Some(now));
    let read = ResidentRead::new(Duration::from_secs(5));
    let mut pressure = Pressure::default();
    pressure.wait(ProjectBinding::from_bytes([66; 32]), &read.demand(), now);

    assert!(
        !pressure.ask_for_exit(&workers, &resources, &registry, now),
        "waiting"
    );
    registry
        .claim_job_id(&lease, job.id)?
        .context("the job did not start")?;
    assert!(resources.running(project).is_none());
    assert!(
        !pressure.ask_for_exit(&workers, &resources, &registry, now),
        "running"
    );
    registry.complete_job(&lease, job.id, JobOutcome::Succeeded { revision: None })?;
    assert!(pressure.ask_for_exit(&workers, &resources, &registry, now));
    release.send(())?;
    Ok(())
}

#[test]
fn resident_reconfiguration_skips_the_old_owner_without_releasing_its_charge() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("runtime");
    local_ipc::prepare_root(&root)?;
    let service = new_instance_id()?;
    let identity = WorkerIdentity {
        service,
        worker: new_instance_id()?,
        project: ProjectBinding::from_bytes([65; 32]),
        fencing_generation: 1,
    };
    let scope = crate::worker_scope::WorkerScope::new();
    let mut workers = BTreeMap::new();
    let (worker, release) = super::super::tests::held_thread_owner(&root, identity, scope.clone())?;
    workers.insert(identity.project, worker);
    let read = ResidentRead::new(Duration::from_secs(5));
    scope.idle.publish(Some(Instant::now()));
    assert!(scope.idle.offer(read.demand()));
    assert!(scope.idle.consider(|| true));

    let mut drains = WorkerResourceDrains::default();
    let policy = Mutex::new(Broker::new(
        service,
        airk_kernel::service_broker::BrokerLimits::service(),
    )?);
    let mut resources = Resources::new(Default::default(), 8, Some(16 << 30))?;
    resources.resident_started(identity)?;
    let configuration = airk_core::service_resources::ResourceConfiguration {
        query_concurrency: 8,
        ..Default::default()
    };
    apply_resource_configuration(
        &root,
        &mut workers,
        &mut drains,
        &mut resources,
        &policy,
        &configuration,
    )?;
    assert!(workers.is_empty());
    assert_eq!(resources.snapshot().configuration.query_concurrency, 8);
    assert_eq!(resources.snapshot().resident_workers, 1);
    assert!(stopping_project(identity.project));

    release.send(())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while stopping_project(identity.project) {
        poll_stopping_owners(&mut drains, Instant::now());
        ensure!(
            Instant::now() < deadline,
            "configuration fixture did not exit"
        );
        std::thread::yield_now();
    }
    Ok(())
}

async fn native_connection(
    root: &Path,
    response: ControlResponse,
) -> Result<(WorkerIdentity, local_ipc::Stream)> {
    let ControlResponse::Connection { role, grant } = response else {
        anyhow::bail!(
            "native connection refused: {}",
            serde_json::to_value(response)?
        );
    };
    let mut pipe = local_ipc::connect(&local_ipc::endpoint(root, &role)?).await?;
    local_ipc::write_message(&mut pipe, &grant, Duration::from_secs(3)).await?;
    let accepted: protocol::Accepted = local_ipc::read_message(&mut pipe, Duration::from_secs(3))
        .await?
        .context("no worker accepted the grant")?;
    assert_eq!(accepted.identity, grant.identity);
    Ok((accepted.identity, pipe))
}

#[tokio::test]
async fn resident_replacement_waits_for_the_old_owners_real_exit() -> Result<()> {
    use airk_core::service::{JobKind, JobState};
    use airk_core::service_resources::ResourceConfiguration;

    let directory = airk_host::test_support::tempdir()?;
    let root = directory.path().join("runtime");
    local_ipc::prepare_root(&root)?;
    let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
    let root = lease.root().to_owned();
    let instance = new_instance_id()?;
    let mut registry = ServiceRegistry::open_for_service(&lease, instance)?;
    registry.record_service_instance(&lease, instance)?;
    let mut bindings = Vec::new();
    for number in [1, 2, 3] {
        let source = directory.path().join(format!("source-{number}"));
        let data = directory.path().join(format!("data-{number}"));
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&data)?;
        std::fs::write(source.join("note.md"), format!("# Synthetic {number}\n"))?;
        airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
        let registration = airk_kernel::service_projects::registration(&source, &data, "test")?;
        registry.register(&registration)?;
        registry.pause(registration.binding, true)?;
        while let Some(job) = registry.pending_job_observation(registration.binding)? {
            registry.cancel_pending(job.id)?;
        }
        let kernel = airk_kernel::Kernel::open_service_collection(&source, Some(data), "test")?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        bindings.push(registration.binding);
    }
    let [a, b, c]: [ProjectBinding; 3] = bindings.try_into().expect("three registered folders");
    let paused = Arc::new(tokio::sync::Notify::new());
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(Some(held));
    let mut hooks = crate::runtime_metadata::project_worker_hooks();
    let signal = paused.clone();
    hooks.hold_idle_exit = Some(Arc::new(move |worker| {
        if worker.project == a
            && let Some(held) = held.lock().unwrap().take()
        {
            signal.notify_one();
            let _ = held.recv_timeout(Duration::from_secs(5));
        }
    }));
    let (log, _guard) = airk_host::service_logs::Log::start(root.clone(), instance);
    let mut config = ResourceConfiguration {
        memory_bytes: Some(2 << 30),
        ..Default::default()
    };
    airk_host::service_resource_policy::save(&root, &config)?;
    let supervisor = Supervisor::start(
        root.clone(),
        instance,
        Arc::new(Mutex::new(Broker::new(
            instance,
            airk_kernel::service_broker::BrokerLimits::service(),
        )?)),
        Arc::new(std::sync::atomic::AtomicBool::new(true)),
        Default::default(),
        log,
        lease,
        hooks,
    )?;
    let configured = supervisor.resource_status();
    assert!(
        matches!(configured, ControlResponse::Resources { observation, .. } if observation.resident_limit == 2)
    );
    let (old, pipe_a) = native_connection(&root, supervisor.connect(a).await).await?;
    drop(pipe_a);
    let (_, _pipe_b) = native_connection(&root, supervisor.connect(b).await).await?;
    assert!(
        registry.pending_job_observation(a)?.is_none(),
        "fixture queued work for the idle owner"
    );
    let start = Instant::now();
    loop {
        let full = supervisor.connect(c).await;
        assert!(matches!(full, ControlResponse::Failure { .. }));
        if tokio::time::timeout(Duration::from_millis(100), paused.notified())
            .await
            .is_ok()
        {
            break;
        }
        ensure!(
            start.elapsed() < Duration::from_secs(2),
            "the one-shot offer did not reach the idle owner: {}",
            serde_json::to_value(supervisor.resource_status())?
        );
    }

    let blocked = supervisor.connect(a).await;
    assert!(
        matches!(blocked, ControlResponse::Failure { code } if code == "previous_workers_draining")
    );
    assert!(
        ProjectLease::acquire(&root, a).is_err(),
        "the paused generation still owns the lease"
    );
    registry.pause(a, false)?;
    let job = registry.enqueue_internal(a, instance, JobKind::Index, new_instance_id()?)?;
    config.query_concurrency = if config.query_concurrency == 4 { 8 } else { 4 };
    let configured = supervisor.configure_resources(config.clone()).await;
    assert!(
        matches!(configured, ControlResponse::Resources { observation, configuration_error: false, .. }
        if observation.configuration.query_concurrency == config.query_concurrency
            && observation.resident_workers == 2)
    );
    assert_eq!(registry.job(job.id)?.state, JobState::Pending);

    release.send(())?;
    let result = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let response = supervisor.connect(a).await;
            match &response {
                ControlResponse::Connection { .. } => break response,
                ControlResponse::Failure { code }
                    if code == "previous_workers_draining"
                        || code == "project_unavailable_or_busy" => {}
                _ => break response,
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("the original folder did not return within its status budget")?;
    let (new, _pipe_a) = native_connection(&root, result).await?;
    assert_ne!(new.worker, old.worker);
    assert!(new.fencing_generation > old.fencing_generation);
    let circuit =
        registry.recovery_budget(&a.to_string(), airk_host::runtime_pair::engine_identity()?)?;
    assert_eq!(circuit.failures, 0);
    Ok(())
}

#[test]
#[ignore = "manual resident start and exit timings with a generated 4,096-file index"]
fn measure_resident_start_and_exit_on_small_and_large_indexes() -> Result<()> {
    for files in [4, 4096] {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().join("runtime");
        let source = owner.path().join("source");
        let data = owner.path().join("data");
        local_ipc::prepare_root(&root)?;
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&data)?;
        let text = "An original synthetic note for the resident worker fixture.\n".repeat(48);
        for id in 0..files {
            std::fs::write(
                source.join(format!("note-{id:04}.md")),
                format!("# Sample {id}\n{text}"),
            )?;
        }
        let service = new_instance_id()?;
        let mut registry = ServiceRegistry::open(&root, service)?;
        airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
        let registration = airk_kernel::service_projects::registration(&source, &data, "timing")?;
        registry.register(&registration)?;
        drop(registry);
        let kernel = airk_kernel::Kernel::open_service_collection(&source, Some(data), "timing")?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let saved = kernel.status()?;
        assert_eq!(saved.files, files);
        drop(kernel);

        let (log, _log_guard) = airk_host::service_logs::Log::start(root.clone(), service);
        let policy = Mutex::new(Broker::new(
            service,
            airk_kernel::service_broker::BrokerLimits::service(),
        )?);
        let mut resources = Resources::new(Default::default(), 8, Some(64 << 30))?;
        let mut drains = WorkerResourceDrains::default();
        let mut pressure = Pressure::default();
        let mut backoff = BTreeMap::new();
        let mut workers = BTreeMap::new();
        let project = registration.binding;
        let context = || WorkerOwnerContext {
            root: &root,
            instance: service,
            gate: None,
            hooks: crate::runtime_metadata::project_worker_hooks(),
        };
        for warmth in ["first owner", "same index reopened"] {
            let started = Instant::now();
            start_worker(
                &mut workers,
                context(),
                registration.clone(),
                false,
                &mut backoff,
                WorkerAdmission {
                    log: &log,
                    policy: &policy,
                    resources: &mut resources,
                    drains: &mut drains,
                    pressure: &mut pressure,
                    demand: None,
                },
            )?;
            let startup = started.elapsed();
            let worker = workers.get_mut(&project).context("owner missing")?;
            let idle = &worker
                .scope
                .as_ref()
                .context("expected a native owner")?
                .idle;
            let ready_by = Instant::now() + Duration::from_secs(5);
            while idle.candidate().is_none() {
                ensure!(Instant::now() < ready_by, "owner did not become idle");
                std::thread::yield_now();
            }
            let read = ResidentRead::new(Duration::from_secs(5));
            let offered = Instant::now();
            idle.offer(read.demand());
            loop {
                if let Some(exit) = worker.child.try_wait()? {
                    assert!(exit.success());
                    break;
                }
                ensure!(
                    offered.elapsed() < Duration::from_secs(5),
                    "owner did not leave"
                );
                std::thread::yield_now();
            }
            let exit = offered.elapsed();
            assert_eq!(resources.snapshot().resident_workers, 1);
            begin_worker_exit(&mut workers, project, &mut drains)?;
            poll_worker_exits(&mut drains, &mut resources, &policy, context())?;
            assert_eq!(resources.snapshot().resident_workers, 0);
            let reaped = offered.elapsed();
            println!(
                "{warmth}, {files} files, {} source bytes: start {startup:?}, exit {exit:?}, reaped {reaped:?}",
                saved.source_bytes
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn first_read_after_idle_exit_starts_with_source_freshness() -> Result<()> {
    first_read_from_new_owner(false).await
}

#[tokio::test]
async fn first_read_after_new_owner_succeeds_does_not_repeat_old_cancellation() -> Result<()> {
    first_read_from_new_owner(true).await
}

async fn first_read_from_new_owner(previously_canceled: bool) -> Result<()> {
    use airk_core::index_freshness::{FreshnessReason, IndexFreshness};
    use airk_core::service::{JobKind, JobState};

    let directory = airk_host::test_support::tempdir()?;
    let root = directory.path().join("runtime");
    local_ipc::prepare_root(&root)?;
    let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
    let root = lease.root().to_owned();
    let instance = new_instance_id()?;
    let mut registry = ServiceRegistry::open_for_service(&lease, instance)?;
    registry.record_service_instance(&lease, instance)?;
    let source = directory.path().join("source");
    let data = directory.path().join("data");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&data)?;
    std::fs::write(source.join("note.md"), "# Synthetic\n")?;
    airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
    let registration = airk_kernel::service_projects::registration(&source, &data, "test")?;
    registry.register(&registration)?;
    let project = registration.binding;
    while let Some(job) = registry.pending_job_observation(project)? {
        registry.cancel_pending(job.id)?;
    }
    if previously_canceled {
        let earlier =
            registry.enqueue_internal(project, instance, JobKind::Index, new_instance_id()?)?;
        assert_eq!(
            registry.cancel_pending(earlier.id)?.state,
            JobState::Canceled
        );
    }
    let job = registry.enqueue_internal(project, instance, JobKind::Index, new_instance_id()?)?;

    let mut hooks = crate::runtime_metadata::project_worker_hooks();
    if previously_canceled {
        // Read before the next periodic sample. Status messages still run
        // the real job and record its result.
        hooks.skip_periodic_freshness = true;
    } else {
        hooks.idle_limit = Duration::from_secs(2);
    }
    let (idle, mut exited) = tokio::sync::mpsc::unbounded_channel();
    hooks.hold_idle_exit = Some(Arc::new(move |worker| {
        let _ = idle.send(worker);
    }));
    let (observed, mut grants) = tokio::sync::mpsc::unbounded_channel();
    hooks.freshness_at_grant = Some(observed);
    let (log, _guard) = airk_host::service_logs::Log::start(root.clone(), instance);
    let supervisor = Supervisor::start(
        root.clone(),
        instance,
        Arc::new(Mutex::new(Broker::new(
            instance,
            airk_kernel::service_broker::BrokerLimits::service(),
        )?)),
        Arc::new(std::sync::atomic::AtomicBool::new(true)),
        Default::default(),
        log,
        lease,
        hooks,
    )?;

    if previously_canceled {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                match registry.job(job.id)?.state {
                    JobState::Succeeded => return Ok::<_, anyhow::Error>(()),
                    JobState::Pending | JobState::Running => {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    state => anyhow::bail!("the next job ended with {state:?}"),
                }
            }
        })
        .await??;
        let (owner, _pipe) = native_connection(&root, supervisor.connect(project).await).await?;
        let (sampled_by, freshness) = grants.try_recv()?;
        assert_eq!(sampled_by, owner);
        assert_eq!(
            freshness.reason,
            Some(FreshnessReason::EvidenceUnavailable),
            "{freshness:?}"
        );
        assert!(freshness.last_reconciled_unix_ms.is_some());
        return Ok(());
    }

    let previous = tokio::time::timeout(Duration::from_secs(30), exited.recv())
        .await?
        .context("no owner entered idle retirement")?;
    assert_eq!(previous.project, project);
    assert_eq!(registry.job(job.id)?.state, JobState::Succeeded);

    // The idle owner can still be draining; retry only the existing setup refusals.
    let response = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            match supervisor.connect(project).await {
                ControlResponse::Failure { code }
                    if code == "previous_workers_draining"
                        || code == "project_unavailable_or_busy" =>
                {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                response => break response,
            }
        }
    })
    .await?;
    let (current, _pipe) = native_connection(&root, response).await?;
    assert_ne!(current.worker, previous.worker);
    assert!(current.fencing_generation > previous.fencing_generation);
    // At grant time the periodic poll cannot have repaired a missing sample.
    let (sampled_by, freshness) = grants.try_recv()?;
    assert_eq!(sampled_by, current);
    assert_eq!(freshness.state, IndexFreshness::Unknown);
    assert_eq!(
        freshness.reason,
        Some(FreshnessReason::Unwatched),
        "{freshness:?}"
    );
    assert!(freshness.last_reconciled_unix_ms.is_some());
    Ok(())
}

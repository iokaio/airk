// SPDX-License-Identifier: Apache-2.0
//! What a start leaves behind when it gives no answer in its time, and what a
//! start with a cause of its own does not. A gate holds the real owner thread
//! where it opens the source folder, so no permission question is needed.
use super::{tests::next_stop_events, *};
use crate::project_worker::StartStep;

/// The real `start_worker` of one saved folder, whose owner stops at `held`
/// until the gate opens.
struct Starts {
    root: PathBuf,
    data: PathBuf,
    service: Incarnation,
    registration: airk_core::service::ProjectRegistration,
    held: Arc<Mutex<Option<StartStep>>>,
    policy: Mutex<Broker>,
    resources: airk_kernel::service_resources::Resources,
    drains: WorkerResourceDrains,
    pressure: Pressure,
    workers: BTreeMap<ProjectBinding, ChildWorker>,
    backoff: BTreeMap<ProjectBinding, (Instant, u32)>,
    log: airk_host::service_logs::Log,
    _log: airk_host::service_logs::Guard,
    _owner: tempfile::TempDir,
}

/// What one start says: its typed state, whether it met the failed start, and
/// whether it is known that the last start gave no answer.
type Said = (Option<&'static str>, bool, bool);

const DRAINING: &str = "previous_workers_draining";
const BACKOFF: &str = "project_restart_backoff";
const EXHAUSTED: &str = "worker_start_exhausted";

impl Starts {
    fn new() -> Result<Self> {
        let owner = airk_host::test_support::tempdir()?;
        let base = owner.path().canonicalize()?;
        let (root, source, data) = (base.join("control"), base.join("source"), base.join("data"));
        local_ipc::prepare_root(&root)?;
        for path in [&source, &data] {
            std::fs::create_dir(path)?;
        }
        std::fs::write(source.join("memo.md"), "# Memo\n")?;
        let service = new_instance_id()?;
        let mut registry = ServiceRegistry::open(&root, service)?;
        airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
        let registration = airk_kernel::service_projects::registration(&source, &data, "start")?;
        registry.register(&registration)?;
        let (log, guard) = airk_host::service_logs::Log::start(root.clone(), service);
        Ok(Self {
            policy: Mutex::new(Broker::new(
                service,
                airk_kernel::service_broker::BrokerLimits::service(),
            )?),
            resources: airk_kernel::service_resources::Resources::new(
                Default::default(),
                8,
                Some(64 << 30),
            )?,
            drains: Default::default(),
            pressure: Default::default(),
            workers: Default::default(),
            backoff: Default::default(),
            held: Default::default(),
            root,
            data,
            service,
            registration,
            log,
            _log: guard,
            _owner: owner,
        })
    }

    fn project(&self) -> ProjectBinding {
        self.registration.binding
    }

    fn hold(&self, step: Option<StartStep>) {
        *self.held.lock().unwrap() = step;
    }

    fn start(&mut self) -> Result<()> {
        let held = self.held.clone();
        let hooks = crate::project_worker::Hooks {
            hold_start: Some(Arc::new(move |step| {
                while *held.lock().unwrap() == Some(step) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            })),
            ..crate::runtime_metadata::project_worker_hooks()
        };
        start_worker(
            &mut self.workers,
            WorkerOwnerContext {
                root: &self.root,
                instance: self.service,
                gate: None,
                hooks,
            },
            self.registration.clone(),
            false,
            &mut self.backoff,
            WorkerAdmission {
                log: &self.log,
                policy: &self.policy,
                resources: &mut self.resources,
                drains: &mut self.drains,
                pressure: &mut self.pressure,
                demand: None,
            },
        )
    }

    fn refused(&mut self) -> Said {
        let error = self.start().expect_err("the start was not refused");
        (
            error
                .downcast_ref::<ConnectionSetupPending>()
                .map(|pending| pending.code()),
            error.is::<WorkerStartFailed>(),
            error.is::<ProjectStartUnanswered>(),
        )
    }

    /// Whether the wait is known to be for the owner of the last allowed start.
    fn waits_for_the_last_start(&mut self) -> bool {
        let error = self.start().expect_err("the start was not refused");
        let last = error.is::<LastStartUnanswered>();
        let draining = matches!(error.downcast_ref(), Some(ConnectionSetupPending::Draining));
        assert!(!last || draining, "{error:#}");
        last
    }

    /// The supervisor's own turn, until the last owner has left.
    fn settle(&mut self) -> Result<()> {
        if !stopping_is_empty() {
            next_stop_events(&mut self.drains)?;
        }
        poll_worker_exits(
            &mut self.drains,
            &mut self.resources,
            &self.policy,
            WorkerOwnerContext {
                root: &self.root,
                instance: self.service,
                gate: None,
                hooks: crate::runtime_metadata::project_worker_hooks(),
            },
        )
    }

    fn failures(&self) -> Result<u32> {
        Ok(ServiceRegistry::open_saved(&self.root)?
            .recovery_budget(
                &self.project().to_string(),
                airk_host::runtime_pair::engine_identity()?,
            )?
            .failures)
    }

    /// Start until the wait after a failed start is over. A held index begins a
    /// wait of its own, and that answer is returned.
    fn after_the_wait(&mut self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match self.start() {
                Err(error)
                    if matches!(
                        error.downcast_ref(),
                        Some(ConnectionSetupPending::RestartBackoff)
                    ) && !error.is::<crate::project_worker::CollectionHeld>()
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                other => return other,
            }
        }
    }
}

/// Neither step of the start may stand for the other. Before the owner names
/// itself it has no identity, and after that it has one and hangs all the same.
#[test]
fn a_start_without_an_answer_is_known_until_the_next_start_answers() -> Result<()> {
    for step in [StartStep::BeforeReady, StartStep::Activated] {
        let mut starts = Starts::new()?;
        starts.hold(Some(step));
        let before = Instant::now();
        assert_eq!(starts.refused(), (None, true, true), "{step:?}");
        assert!(before.elapsed() >= Duration::from_secs(10), "{step:?}");
        assert_eq!(starts.failures()?, 1, "{step:?}");
        let identified = STOPPING.with(|entries| {
            entries
                .borrow()
                .iter()
                .any(|entry| entry.worker.identity.is_some())
        });
        assert_eq!(identified, step == StartStep::Activated);

        // Its owner has not left.
        assert_eq!(starts.refused(), (Some(DRAINING), false, true), "{step:?}");
        // It has left, and the next start waits.
        starts.hold(None);
        starts.settle()?;
        assert_eq!(starts.refused(), (Some(BACKOFF), false, true), "{step:?}");
        assert_eq!(starts.failures()?, 1, "a wait is no failed start");

        // An answer ends it. An ordinary stop of that owner says nothing about
        // the folder, nor does the wait after a failure of its work.
        starts.after_the_wait()?;
        let project = starts.project();
        begin_worker_exit(&mut starts.workers, project, &mut starts.drains)?;
        assert_eq!(starts.refused(), (Some(DRAINING), false, false), "{step:?}");
        starts.settle()?;
        worker_failed(
            &starts.root,
            &mut starts.backoff,
            project,
            Instant::now(),
            &starts.log,
        );
        assert_eq!(starts.refused(), (Some(BACKOFF), false, false), "{step:?}");
    }
    Ok(())
}

/// The third failed start keeps its own state, during the start and after it.
/// While its owner has not left, the folder only waits for that owner, also when
/// it is quarantined: starts that are used up are no start that is tried again.
/// An operator's restart gives the folder new starts and ends that.
#[test]
fn an_unanswered_third_start_is_exhausted() -> Result<()> {
    for step in [StartStep::BeforeReady, StartStep::Activated] {
        let mut starts = Starts::new()?;
        {
            let mut registry = ServiceRegistry::open(&starts.root, starts.service)?;
            let engine = airk_host::runtime_pair::engine_identity()?;
            registry.recovery_failed(&starts.project().to_string(), engine, 1)?;
        }
        starts.hold(Some(step));
        assert_eq!(starts.refused(), (None, true, true), "{step:?}");
        assert_eq!(starts.refused(), (Some(DRAINING), false, true), "{step:?}");
        assert!(!starts.waits_for_the_last_start(), "{step:?}");
        assert_eq!(starts.failures()?, 2, "{step:?}");
        starts.hold(None);
        starts.settle()?;
        assert_eq!(starts.refused(), (Some(BACKOFF), false, true), "{step:?}");
        assert!(!starts.waits_for_the_last_start(), "{step:?}");

        starts.hold(Some(step));
        let third = starts.after_the_wait().expect_err("the third start hangs");
        assert!(
            matches!(
                third.downcast_ref(),
                Some(ConnectionSetupPending::RestartExhausted)
            ),
            "{step:?}: {third:#}"
        );
        assert!(!third.is::<WorkerStartFailed>(), "{step:?}: {third:#}");
        assert!(!third.is::<ProjectStartUnanswered>(), "{step:?}: {third:#}");
        assert!(!third.is::<LastStartUnanswered>(), "{step:?}: {third:#}");
        assert_eq!(starts.failures()?, 3, "{step:?}");
        // Its owner has not left, first on its way and then quarantined.
        for quarantined in [false, true] {
            if quarantined {
                let later = Instant::now() + OWNER_STOP_GRACE + IN_PROCESS_DRAIN;
                for now in [later, later + IN_PROCESS_DRAIN] {
                    poll_stopping_owners(&mut starts.drains, now);
                }
            }
            assert_eq!(stopping_quarantined().0, quarantined, "{step:?}");
            assert_eq!(starts.refused(), (Some(DRAINING), false, false), "{step:?}");
            assert!(starts.waits_for_the_last_start(), "{step:?}");
        }
        let circuit = starts.backoff.remove(&starts.project());
        assert_eq!(starts.refused(), (Some(DRAINING), false, true), "{step:?}");
        assert!(!starts.waits_for_the_last_start(), "{step:?}");
        starts
            .backoff
            .insert(starts.project(), circuit.context("no circuit")?);
        starts.hold(None);
        starts.settle()?;
        assert_eq!(
            starts.refused(),
            (Some(EXHAUSTED), false, false),
            "{step:?}"
        );
        assert!(!starts.waits_for_the_last_start(), "{step:?}");
        assert_eq!(starts.failures()?, 3, "{step:?}");
    }
    Ok(())
}

/// Starts that were used up in another way say nothing about the last one: here
/// an owner that had answered leaves in the ordinary way.
#[test]
fn an_ordinary_stop_with_used_up_starts_is_only_a_wait() -> Result<()> {
    let mut starts = Starts::new()?;
    starts.start()?;
    let project = starts.project();
    begin_worker_exit(&mut starts.workers, project, &mut starts.drains)?;
    for _ in 0..3 {
        worker_failed(
            &starts.root,
            &mut starts.backoff,
            project,
            Instant::now(),
            &starts.log,
        );
    }
    assert_eq!(starts.failures()?, 3);
    assert_eq!(starts.refused(), (Some(DRAINING), false, false));
    assert!(!starts.waits_for_the_last_start());
    starts.settle()?;
    assert_eq!(starts.refused(), (Some(EXHAUSTED), false, false));
    Ok(())
}

/// A start that reports its own cause proves something else, also right after
/// one that gave no answer: an index held by other work, and storage that is
/// gone.
#[test]
fn a_start_with_a_cause_of_its_own_is_not_unanswered() -> Result<()> {
    let mut starts = Starts::new()?;
    starts.hold(Some(StartStep::BeforeReady));
    assert_eq!(starts.refused(), (None, true, true));
    starts.hold(None);
    starts.settle()?;
    let lock = starts.data.join("collections-1.4/start/manifest.lock");
    std::fs::create_dir_all(lock.parent().context("lock parent")?)?;
    let selection = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock)?;
    selection.lock()?;
    let held = starts.after_the_wait().expect_err("the index is held");
    assert!(
        held.is::<crate::project_worker::CollectionHeld>(),
        "{held:#}"
    );
    assert!(!held.is::<ProjectStartUnanswered>(), "{held:#}");
    starts.settle()?;
    assert_eq!(starts.refused(), (Some(BACKOFF), false, false));
    assert_eq!(starts.failures()?, 1, "a held index is no failed start");
    selection.unlock()?;
    drop(selection);

    std::fs::rename(&starts.data, starts.data.with_extension("gone"))?;
    let missing = starts.after_the_wait().expect_err("the storage is gone");
    assert!(missing.is::<WorkerStartFailed>(), "{missing:#}");
    assert!(!missing.is::<ProjectStartUnanswered>(), "{missing:#}");
    starts.settle()?;
    assert_eq!(starts.refused(), (Some(BACKOFF), false, false));
    assert_eq!(starts.failures()?, 2);
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! What a caller reads while watchers fail for good, and while a watcher gives
//! up its adapter. Everything is real except the failures and the slow end of
//! an adapter: the folders, the index, the registry, the supervisor, its
//! watchers and their reply thread. Every wait is for a result, under a
//! deadline.
use super::*;
use crate::source_worker::adapter_fault;
use airk_core::{
    index_freshness::{
        AttemptOutcome, FolderFreshness, FreshnessReason as Reason, IndexFreshness as State,
        RefreshAttempt,
    },
    service::{JobOutcome, WorkerIdentity},
};
use airk_kernel::{Kernel, RefreshRequest};
use airk_store::service::ProjectLease;

/// One watched folder with its project owner, as the service holds it.
struct Folder {
    runtime: PathBuf,
    identity: WorkerIdentity,
    sources: SourceSupervisor,
    kernel: Kernel,
    registry: ServiceRegistry,
    lease: ProjectLease,
    /// Another folder that the same watchers serve.
    beside: Option<(ProjectBinding, ProjectLease)>,
    deadline: Instant,
    /// Last, because it can only be removed once nothing has a file open there.
    _owner: tempfile::TempDir,
}

impl Folder {
    fn start(log: &airk_host::service_logs::Log, service: Incarnation) -> Result<Self> {
        Self::start_beside(log, service, None)
    }
    /// With another watched folder of this name, if one is given.
    fn start_beside(
        log: &airk_host::service_logs::Log,
        service: Incarnation,
        beside: Option<&str>,
    ) -> Result<Self> {
        let owner = airk_host::test_support::tempdir()?;
        let base = owner.path().canonicalize()?;
        let (source, data, runtime) =
            (base.join("source"), base.join("data"), base.join("control"));
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&data)?;
        std::fs::write(source.join("note.txt"), "saved\n")?;
        crate::local_ipc::prepare_root(&runtime)?;
        adapter_fault::arm(&runtime);

        let mut registry = ServiceRegistry::open(&runtime, service)?;
        let registration =
            airk_kernel::service_projects::planned_registration(&source, &data, "last-failure")?;
        let project = registration.binding;
        registry.register(&registration)?;
        let mut lease = ProjectLease::acquire(&runtime, project)?;
        let fencing_generation = registry.admit_worker(&mut lease)?;
        registry.record_watch_roots(&lease, &[])?;
        registry.configure_watch(project, true)?;
        let beside = match beside {
            Some(name) => {
                let (source, data) = (base.join(name), base.join(format!("{name}-data")));
                std::fs::create_dir(&source)?;
                std::fs::create_dir(&data)?;
                let registration =
                    airk_kernel::service_projects::planned_registration(&source, &data, name)?;
                let project = registration.binding;
                registry.register(&registration)?;
                let mut lease = ProjectLease::acquire(&runtime, project)?;
                registry.admit_worker(&mut lease)?;
                registry.record_watch_roots(&lease, &[])?;
                registry.configure_watch(project, true)?;
                Some((project, lease))
            }
            None => None,
        };

        let sources = SourceSupervisor::start(runtime.clone(), service, log.clone())?;
        let identity = WorkerIdentity {
            service,
            worker: new_instance_id()?,
            project,
            fencing_generation,
        };
        let board = sources.continuity();
        let kernel = Kernel::open_service_collection(&source, Some(data), "last-failure")?
            .with_service_freshness(identity, Arc::new(move || board.reading(project)))?;
        Ok(Self {
            _owner: owner,
            runtime,
            identity,
            lease,
            beside,
            registry,
            kernel,
            sources,
            deadline: Instant::now() + Duration::from_secs(120),
        })
    }
    fn until<T>(
        &mut self,
        what: &str,
        mut found: impl FnMut(&mut Self) -> Result<Option<T>>,
    ) -> Result<T> {
        loop {
            // A wake makes the coordinator look at its folders now.
            self.sources.wake_handle().changed();
            if let Some(found) = found(self)? {
                return Ok(found);
            }
            ensure!(Instant::now() < self.deadline, "not in time: {what}");
            adapter_fault::workers(&self.runtime, Duration::from_millis(50));
        }
    }
    /// One sample as the project supervisor takes it, and the answer that the
    /// folder's reader gets from it.
    fn answer(&mut self) -> Result<FolderFreshness> {
        let project = self.identity.project;
        let reading = self.sources.continuity().reading(project);
        let sample = self
            .registry
            .source_freshness(project, now_ms()?, reading)?;
        if let Some(attempt) = &sample.attempt
            && attempt.outcome == AttemptOutcome::Succeeded
            && let Some(job) = attempt.job
        {
            self.sources.continuity().close(project, job);
        }
        self.kernel
            .observe_service_freshness(self.identity, Some(sample))?;
        Ok(self.kernel.index_freshness())
    }
    /// Carry out the scan that is due, as the project's owner does. `None` if
    /// none is due, or if a newer request took its place before it was queued.
    fn scan(&mut self) -> Result<Option<()>> {
        let project = self.identity.project;
        let now = now_ms()?;
        let due = self.registry.due_source_projects(None, now, 32)?;
        let Some((_, revision)) = due.into_iter().find(|(due, _)| *due == project) else {
            return Ok(None);
        };
        let job = match self.registry.enqueue_source_reconcile(
            project,
            self.identity.service,
            new_instance_id()?,
            revision,
            now,
        ) {
            Ok(job) => job,
            Err(error) => {
                let asked = self.registry.watch(project)?.observation.requested_revision;
                ensure!(asked > revision, "scan {revision} was refused: {error:#}");
                return Ok(None);
            }
        };
        let job = self
            .registry
            .claim_job_id(&self.lease, job.id)?
            .context("the scan cannot be claimed")?;
        let reading = self.sources.continuity().reading(project);
        let (_, receipt) = self.kernel.refresh_service_sources(RefreshRequest {
            refresh: Some(RefreshAttempt {
                job_id: job.id,
                attempt: job.attempts,
            }),
            explicit: false,
            watch: Some(self.registry.watch_opening(project, reading)?),
        })?;
        let outcome = JobOutcome::Succeeded {
            revision: Some(receipt.proof.publication),
        };
        // Dated when the scan is settled, as the project's supervisor dates it.
        self.registry
            .complete_job_at(&self.lease, job.id, outcome, now_ms()?)?;
        Ok(Some(()))
    }
    /// Whether the status calls watching available and blocked, and its counts.
    fn status(&self) -> Result<(bool, bool, [Option<u16>; 3])> {
        let ControlResponse::SourceStatus {
            available,
            blocked,
            watched_directories,
            projects,
            pending_events,
            ..
        } = self.sources.status()
        else {
            anyhow::bail!("no source status");
        };
        let counts = [watched_directories, projects, pending_events];
        Ok((available, blocked, counts))
    }
    /// What the registry says about the folder's watch.
    fn watch(&self) -> Result<(u16, WatchBackend, Option<WatchFailure>)> {
        let watch = self.registry.watch(self.identity.project)?.observation;
        Ok((watch.native_roots, watch.backend, watch.failure))
    }
    /// The live answer of a watcher that covers the folder now: the folder was
    /// scanned since that watcher began, and its board reading names it.
    fn covered_by(&mut self, watcher: Incarnation) -> Result<FolderFreshness> {
        let project = self.identity.project;
        self.until("a folder that this watcher covers", |folder| {
            folder.scan()?;
            let named = folder
                .sources
                .continuity()
                .reading(project)
                .is_some_and(|reading| {
                    reading.mark.watcher == watcher && reading.mark.gap_epoch.is_some()
                });
            let answer = folder.answer()?;
            Ok((named && answer.state == State::Current).then_some(answer))
        })
    }
    /// End native watching for good while the kernel holds one current sample.
    /// The kernel answers from that sample, before any new one, as soon as the
    /// board no longer supports it. Then the registry holds the dated stop that
    /// Admin reads, with the last completed check unchanged. Returns the date
    /// of that check.
    fn stop(&mut self, watcher: Incarnation, end: impl FnOnce(&Path)) -> Result<u64> {
        let project = self.identity.project;
        let covered = self.covered_by(watcher)?;
        assert_eq!(covered.reason, None, "{covered:?}");
        let checked = covered.last_reconciled_unix_ms.context("no check date")?;
        // The registry dates the same check when its job is settled, a moment later.
        let settled = self.registry.watch(project)?.observation;
        let settled = settled.last_reconciled_unix_ms.context("not settled")?;
        assert!(settled >= checked, "{settled} is before {checked}");
        assert_eq!(self.watch()?, (1, WatchBackend::Native, None));
        let sampled = Instant::now();
        let before_ms = now_ms()?;

        end(&self.runtime);
        self.until("a board that no longer names the watcher", |folder| {
            let reading = folder.sources.continuity().reading(project);
            let named = reading.is_some_and(|reading| {
                reading.mark.watcher == watcher && reading.mark.gap_epoch.is_some()
            });
            Ok((!named).then_some(()))
        })?;
        let cached = self.kernel.index_freshness();
        assert_ne!(cached.state, State::Current, "{cached:?}");
        assert_eq!(cached.last_reconciled_unix_ms, Some(checked), "{cached:?}");
        // While the sample is still recent, only the board can have ended it.
        if sampled.elapsed() < Duration::from_millis(4500) {
            assert_eq!(
                (cached.state, cached.reason),
                (State::Unknown, Some(Reason::WatchGap)),
                "{cached:?}"
            );
        }

        let stopped = self.until("the dated stop in the registry", |folder| {
            let watch = folder.registry.watch(project)?.observation;
            let stopped = watch.backend == WatchBackend::Disabled;
            Ok(stopped.then_some(watch))
        })?;
        // What Admin reads as a stop (see `packages/admin/test/watchStopped.json`).
        assert!(stopped.enabled);
        assert_eq!(stopped.native_roots, 0);
        assert_eq!(stopped.failure, Some(WatchFailure::BackendUnavailable));
        let at = stopped.observed_unix_ms.context("the stop has no date")?;
        assert!(at >= before_ms, "{at} is before the stop at {before_ms}");
        assert_eq!(stopped.last_reconciled_unix_ms, Some(settled));
        self.until("the status that watching stopped", |folder| {
            Ok((folder.status()? == (false, true, [None; 3])).then_some(()))
        })?;
        Ok(checked)
    }
    /// Scans go on. Each gets a date, and none of them brings the answer back.
    fn scans_go_on(&mut self, checked: u64) -> Result<()> {
        adapter_fault::set_scan_period(&self.runtime, Duration::from_millis(1));
        let mut date = checked;
        for _ in 0..2 {
            self.until("a periodic scan", Folder::scan)?;
            let answer = self.answer()?;
            assert_eq!(
                (answer.state, answer.reason),
                (State::Unknown, Some(Reason::WatchGap)),
                "{answer:?}"
            );
            let next = answer.last_reconciled_unix_ms.context("no check date")?;
            assert!(next > date, "{next} is not after {date}");
            date = next;
            assert_eq!(self.status()?, (false, true, [None; 3]));
            let watch = self.watch()?;
            assert_eq!(
                watch,
                (
                    0,
                    WatchBackend::Disabled,
                    Some(WatchFailure::BackendUnavailable)
                )
            );
        }
        Ok(())
    }
}
fn now_ms() -> Result<u64> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    Ok(u64::try_from(now.as_millis())?)
}
/// A private log root for one test.
fn log_root() -> Result<(tempfile::TempDir, PathBuf)> {
    let logs = airk_host::test_support::tempdir()?;
    let root = logs.path().canonicalize()?.join("logs");
    crate::local_ipc::prepare_root(&root)?;
    Ok((logs, root))
}

/// The restart limit ends watching. The last watcher covered the folder live
/// before its adapter failed.
#[test]
fn after_the_last_failure_nothing_counts_as_watched_and_scans_go_on() -> Result<()> {
    let service = new_instance_id()?;
    let (_logs, log_root) = log_root()?;
    let (log, _log_guard) = airk_host::service_logs::Log::start(log_root, service);
    let mut folder = Folder::start(&log, service)?;
    let runtime = folder.runtime.clone();
    folder.until("a status with one folder", |folder| {
        let (available, blocked, [directories, projects, _]) = folder.status()?;
        let shown = available && !blocked && directories == Some(1) && projects == Some(1);
        Ok(shown.then_some(()))
    })?;

    let mut workers = Vec::new();
    for failure in 1..=WATCH_FAILURES as usize {
        workers = folder.until("the next watcher", |folder| {
            let workers = adapter_fault::workers(&folder.runtime, Duration::ZERO);
            Ok((workers.len() == failure).then_some(workers))
        })?;
        if failure < WATCH_FAILURES as usize {
            adapter_fault::fail(&runtime);
        }
    }
    let last = *workers.last().context("no watcher")?;
    let checked = folder.stop(last, adapter_fault::fail)?;
    folder.scans_go_on(checked)?;
    let workers = adapter_fault::workers(&runtime, Duration::ZERO);
    assert_eq!(workers.len(), WATCH_FAILURES as usize, "{workers:?}");
    Ok(())
}

/// No further adapter can be created in this process. The running watcher
/// stops, none replaces it, and the folder says so as after the last failure.
#[test]
fn a_process_without_further_adapters_stops_watching_as_the_last_failure_does() -> Result<()> {
    let service = new_instance_id()?;
    let (_logs, log_root) = log_root()?;
    let (log, _log_guard) = airk_host::service_logs::Log::start(log_root, service);
    let mut folder = Folder::start(&log, service)?;
    let runtime = folder.runtime.clone();
    let first = folder.until("a watcher", |folder| {
        let workers = adapter_fault::workers(&folder.runtime, Duration::ZERO);
        Ok(workers.first().copied())
    })?;
    let checked = folder.stop(first, adapter_fault::exhaust_adapters)?;
    folder.scans_go_on(checked)?;
    let workers = adapter_fault::workers(&runtime, Duration::ZERO);
    assert_eq!(workers, [first]);
    Ok(())
}

/// Fencing the other folder's source policy gives up the adapter that both
/// folders share, and ending it can take seconds. Before it starts to end, the
/// board no longer vouches for this folder, so its cached answer is no longer
/// `current`. The same watcher then goes on and covers the folder again.
#[test]
fn a_slow_adapter_end_starts_after_the_board_withdrew_the_other_folder() -> Result<()> {
    let service = new_instance_id()?;
    let (_logs, log_root) = log_root()?;
    let (log, _log_guard) = airk_host::service_logs::Log::start(log_root, service);
    let mut folder = Folder::start_beside(&log, service, Some("fenced"))?;
    let runtime = folder.runtime.clone();
    let project = folder.identity.project;
    let fenced = folder.beside.as_ref().context("no other folder")?.0;
    let watcher = folder.until("a watcher", |folder| {
        let workers = adapter_fault::workers(&folder.runtime, Duration::ZERO);
        Ok(workers.first().copied())
    })?;
    let covered = folder.covered_by(watcher)?;
    assert_eq!(covered.reason, None, "{covered:?}");

    adapter_fault::hold_ending(&runtime);
    let wake = folder.sources.wake_handle();
    let operation = new_instance_id()?;
    let fence = std::thread::spawn(move || wake.fence_policy(fenced, operation));
    folder.until("a watcher held where its adapter ends", |folder| {
        Ok(adapter_fault::ending_held(&folder.runtime).then_some(()))
    })?;
    // The adapter has not begun to end.
    let reading = folder
        .sources
        .continuity()
        .reading(project)
        .context("the folder has no reading")?;
    assert_eq!(reading.mark.watcher, watcher, "{reading:?}");
    assert_eq!(reading.mark.gap_epoch, None, "{reading:?}");
    assert_eq!(reading.closed, None, "{reading:?}");
    let cached = folder.kernel.index_freshness();
    assert_ne!(cached.state, State::Current, "{cached:?}");
    assert_eq!(
        cached.last_reconciled_unix_ms, covered.last_reconciled_unix_ms,
        "{cached:?}"
    );

    adapter_fault::release_ending(&runtime);
    fence
        .join()
        .map_err(|_| anyhow::anyhow!("the fence panicked"))??;
    folder.covered_by(watcher)?;
    assert_eq!(adapter_fault::workers(&runtime, Duration::ZERO), [watcher]);
    Ok(())
}

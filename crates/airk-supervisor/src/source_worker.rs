// SPDX-License-Identifier: Apache-2.0
//! Read-only directory notifications on a supervised thread of the service.
use crate::{
    source_protocol::{self as protocol, Command, Reply},
    worker_transport::{FrameSink, FrameSource},
};
use airk_core::service::{PROTOCOL_VERSION, ProjectBinding};
use airk_kernel::source_watch::{Binding, SourceWatcher};
use airk_store::service::registry::{ServiceRegistry, source_scope_retryable};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Where the watcher's and its supervisor's common clock starts. Both are
/// threads of the service process. A moment, unlike an age, stays true however
/// long its frame waits to be read.
static CLOCK: LazyLock<Instant> = LazyLock::new(Instant::now);

/// `at` on the common clock. `None` if it lies before the clock's start.
fn clock_ms(at: Instant) -> Option<u64> {
    let since = at.checked_duration_since(*CLOCK)?;
    u64::try_from(since.as_millis()).ok()
}

pub(crate) fn clock_instant(ms: u64) -> Option<Instant> {
    CLOCK.checked_add(Duration::from_millis(ms))
}

/// How long the watcher waits for the service to take up the replies that say
/// which folders it no longer watches, before it ends the adapter that watched
/// them. The service's reply thread takes up each reply at once, so only a
/// service that has stopped reading takes this long. The watcher then ends.
const WITHDRAWAL_LIMIT: Duration = Duration::from_secs(2);

/// The watcher's standing on the service's continuity board, which the
/// service's reply thread writes from the watcher's replies.
pub(crate) trait Standing: Send {
    /// Nothing that this watcher vouched for counts any longer.
    fn release(&self);
    /// Wait until the reply thread has taken up the first `sent` replies, or
    /// the board no longer accepts this watcher. False if neither happens
    /// within `limit`.
    fn settle(&self, sent: u64, limit: Duration) -> bool;
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    fn test_time(&self, _: Option<Instant>) {}
}

/// The watcher's replies, and its standing. Dropping them ends that standing
/// at once, so nothing that the watcher vouched for counts any longer,
/// whatever replies still wait to be read.
struct Outgoing {
    sink: Box<dyn FrameSink<Reply>>,
    standing: Box<dyn Standing>,
    /// Every reply sent so far.
    sent: u64,
}

impl Outgoing {
    fn send(&mut self, reply: Reply) -> Result<()> {
        self.sink.send(reply)?;
        self.sent += 1;
        Ok(())
    }
    /// Wait until the board shows every reply sent so far. Call this after the
    /// replies that withdraw folders and before the adapter that watched them
    /// ends, which can take seconds.
    fn settle(&self) -> Result<()> {
        ensure!(
            self.standing.settle(self.sent, WITHDRAWAL_LIMIT),
            "the service did not take up the withdrawn folders in time"
        );
        Ok(())
    }
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        self.standing.release();
    }
}

struct Pending {
    registration: airk_core::service::ProjectRegistration,
    epoch: u64,
    observed: bool,
    expected: u16,
    digest: airk_core::identity::Sha256Digest,
    roots: Vec<String>,
}

fn source_policy(
    registry: &ServiceRegistry,
    project: ProjectBinding,
) -> Result<Option<airk_core::source_policy::SourcePolicy>> {
    if registry
        .catalog_state()?
        .is_some_and(|state| state.authority_contract >= 1)
    {
        let index = registry
            .catalog_index_for_binding(project)?
            .context("watcher has no current native index binding")?;
        registry.catalog_source_policy(index.id)
    } else {
        Ok(None)
    }
}

/// The folders that the exclusions of these indexes remember, as they are saved.
fn read_remembered(runtime: PathBuf) -> airk_kernel::source_watch::ReadRemembered {
    Box::new(move |projects| {
        let deadline = Instant::now() + Duration::from_millis(100);
        ServiceRegistry::with_saved_before(&runtime, Some(deadline), None, |registry| {
            projects
                .iter()
                .map(|project| registry.remembered_folders(*project))
                .collect()
        })
    })
}

fn install_policy_observation(
    watcher: &mut SourceWatcher,
    pending: Pending,
    policy: Result<(
        Option<airk_core::source_policy::SourcePolicy>,
        Vec<airk_core::remembered_folders::RememberedFolder>,
    )>,
) -> Result<bool> {
    // Unknown policy is not a successful legacy/no-policy observation. The
    // Kernel's unobserved-binding boundary removes traversal and publishes an
    // explicit MetadataUnavailable observation without opening source inputs.
    let (configuration_observed, (source_policy, saved)) = match policy {
        Ok(policy) => (pending.observed, policy),
        Err(_) => (false, (None, Vec::new())),
    };
    watcher.install(Binding {
        registration: pending.registration,
        epoch: pending.epoch,
        configuration_observed,
        additional_roots: pending.roots,
        remembered: airk_kernel::remembered_folders::known(source_policy.as_ref(), &saved),
        source_policy,
    })
}

fn cleanup_removed_project(
    init: &protocol::Init,
    removal_registry: &mut Option<ServiceRegistry>,
    failed_removals: &mut BTreeSet<ProjectBinding>,
    project: ProjectBinding,
) -> Reply {
    let deadline = Instant::now() + Duration::from_millis(100);
    let result: Result<bool> = (|| {
        if removal_registry.is_none() {
            *removal_registry = Some(
                ServiceRegistry::open(&init.runtime, init.service)
                    .context("open project removal registry")?,
            );
        }
        let registry = removal_registry.as_mut().expect("opened removal registry");
        registry.with_busy_deadline(deadline, |registry| {
            airk_host::service_logs::with_registry_write_log(&init.runtime, || {
                registry.purge_removed_project_turn(project)
            })
        })
    })();
    let (complete, failed) = match result {
        Ok(complete) => (complete, false),
        Err(error) if source_scope_retryable(&error) => (false, false),
        Err(error) => {
            if failed_removals.insert(project) {
                let error = error.context(format!("cleanup retired project {project}"));
                let _ = airk_host::service_logs::record_service_error(
                    &init.runtime,
                    "project_removal",
                    "project_removal_failed",
                    &error,
                );
            }
            (false, true)
        }
    };
    if !failed {
        failed_removals.remove(&project);
    }
    Reply::RemovalResult {
        project,
        complete,
        failed,
    }
}

#[cfg(test)]
mod policy_tests;

/// Lets a test end the adapter of the watcher that runs for a runtime root, hold
/// the watcher where a given-up adapter ends, see the watchers that ran there,
/// and set the period of its scans.
#[cfg(all(test, windows))]
pub(crate) mod adapter_fault {
    use super::*;
    use airk_core::identity::Incarnation;
    use std::{
        path::{Path, PathBuf},
        sync::{Condvar, Mutex},
    };

    #[derive(Default)]
    struct Fixture {
        workers: Vec<Incarnation>,
        faults: usize,
        scan_period: Option<Duration>,
        /// As if no further adapter could be created in this process.
        exhausted: bool,
        /// The next given-up adapter waits to end until the test lets it go,
        /// as when Windows is slow to finish the reads that it cancels.
        hold: bool,
        /// A watcher is held there now.
        held: bool,
    }
    static FIXTURES: Mutex<BTreeMap<PathBuf, Fixture>> = Mutex::new(BTreeMap::new());
    static TURNED: Condvar = Condvar::new();

    pub(crate) fn arm(root: &Path) {
        let mut fixtures = FIXTURES.lock().unwrap();
        fixtures.insert(root.into(), Fixture::default());
    }
    fn change(root: &Path, change: impl FnOnce(&mut Fixture)) {
        change(FIXTURES.lock().unwrap().get_mut(root).unwrap());
    }
    /// End the adapter in the next turn that a watcher takes.
    pub(crate) fn fail(root: &Path) {
        change(root, |fixture| fixture.faults += 1);
    }
    pub(crate) fn exhaust_adapters(root: &Path) {
        change(root, |fixture| fixture.exhausted = true);
    }
    pub(crate) fn adapters_exhausted(root: &Path) -> bool {
        FIXTURES
            .lock()
            .unwrap()
            .get(root)
            .is_some_and(|fixture| fixture.exhausted)
    }
    pub(crate) fn hold_ending(root: &Path) {
        change(root, |fixture| fixture.hold = true);
    }
    /// Whether a watcher waits where its given-up adapter ends.
    pub(crate) fn ending_held(root: &Path) -> bool {
        FIXTURES
            .lock()
            .unwrap()
            .get(root)
            .is_some_and(|fixture| fixture.held)
    }
    pub(crate) fn release_ending(root: &Path) {
        change(root, |fixture| fixture.hold = false);
        TURNED.notify_all();
    }
    /// Where a given-up adapter ends. A held watcher waits here, for at most a
    /// minute.
    pub(super) fn ending(init: &protocol::Init) {
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut fixtures = FIXTURES.lock().unwrap();
        let Some(fixture) = fixtures.get_mut(&init.runtime) else {
            return;
        };
        fixture.held = fixture.hold;
        TURNED.notify_all();
        while fixtures[&init.runtime].hold {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            fixtures = TURNED.wait_timeout(fixtures, remaining).unwrap().0;
        }
        fixtures.get_mut(&init.runtime).unwrap().held = false;
    }
    pub(crate) fn set_scan_period(root: &Path, period: Duration) {
        change(root, |fixture| fixture.scan_period = Some(period));
    }
    pub(crate) fn scan_period(root: &Path) -> Option<Duration> {
        FIXTURES.lock().unwrap().get(root)?.scan_period
    }
    pub(super) fn turn(init: &protocol::Init, watcher: &SourceWatcher) {
        if let Some(fixture) = FIXTURES.lock().unwrap().get_mut(&init.runtime) {
            if fixture.workers.last() != Some(&init.worker) {
                fixture.workers.push(init.worker);
            }
            if fixture.faults > 0 {
                fixture.faults -= 1;
                watcher.fail_adapter();
            }
            TURNED.notify_all();
        }
    }
    /// The watchers that have taken a turn, after the next turn of any watcher
    /// or after this wait.
    pub(crate) fn workers(root: &Path, wait: Duration) -> Vec<Incarnation> {
        let fixtures = FIXTURES.lock().unwrap();
        let (fixtures, _) = TURNED.wait_timeout(fixtures, wait).unwrap();
        fixtures[root].workers.clone()
    }
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
mod test_notice_hold {
    use super::*;
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, SocketAddrV4, TcpStream},
        path::Path,
    };

    const LIMIT: Duration = Duration::from_secs(20);

    pub(super) struct Hold {
        socket: TcpStream,
        armed: Arc<AtomicBool>,
        noticed: mpsc::Receiver<()>,
    }

    impl Hold {
        pub(super) fn connect(watcher: &mut SourceWatcher) -> Result<Option<Self>> {
            let Some(port) = std::env::var_os("AIRK_TEST_WATCH_HOLD_PORT") else {
                return Ok(None);
            };
            let port = port.to_str().context("test watch hold port")?.parse()?;
            let target = std::env::var_os("AIRK_TEST_WATCH_HOLD_TARGET")
                .context("test watch hold relative path")?;
            let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
            let socket = TcpStream::connect_timeout(&address.into(), LIMIT)?;
            socket.set_nonblocking(true)?;
            socket.set_read_timeout(Some(LIMIT))?;
            socket.set_write_timeout(Some(LIMIT))?;
            let (notify, noticed) = mpsc::sync_channel(1);
            let armed = Arc::new(AtomicBool::new(false));
            let watch_armed = armed.clone();
            watcher.observe_test_windows_events(move |event| {
                if watch_armed.load(Ordering::Acquire)
                    && event
                        .paths
                        .iter()
                        .any(|path| path.ends_with(Path::new(&target)))
                {
                    let _ = notify.try_send(());
                }
            });
            Ok(Some(Self {
                socket,
                armed,
                noticed,
            }))
        }

        pub(super) fn after_pulse(
            &mut self,
            reply: &Outgoing,
            emptied: Option<Instant>,
        ) -> Result<()> {
            let Some(emptied) = emptied else {
                return Ok(());
            };
            let mut command = [0];
            match self.socket.read(&mut command) {
                Ok(0) => return Ok(()),
                Ok(_) => ensure!(command[0] == b'h', "invalid test watch hold request"),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(error.into()),
            }
            reply.settle()?;
            // Retain the genuine empty pulse while the test drives the read.
            // This clock applies only to the board's silence check during the hold.
            reply.standing.test_time(Some(emptied));
            let result = self.hold();
            reply.standing.test_time(None);
            result
        }

        fn hold(&mut self) -> Result<()> {
            self.socket.set_nonblocking(false)?;
            self.armed.store(true, Ordering::Release);
            let result = (|| -> Result<()> {
                self.socket.write_all(b"h")?;
                self.noticed
                    .recv_timeout(LIMIT)
                    .context("native edit did not reach the watcher")?;
                self.socket.write_all(b"n")?;
                let mut release = [0];
                self.socket.read_exact(&mut release)?;
                ensure!(release[0] == b'r', "invalid test watch release");
                Ok(())
            })();
            self.armed.store(false, Ordering::Release);
            self.socket.set_nonblocking(true)?;
            result
        }
    }
}

/// The one source watcher. It holds the source-watch lease until its adapter has
/// ended and this function returns.
pub(crate) fn serve(
    init: protocol::Init,
    mut commands: Box<dyn FrameSource<Command>>,
    replies: Box<dyn FrameSink<Reply>>,
    standing: Box<dyn Standing>,
) -> Result<()> {
    let mut outgoing = Outgoing {
        sink: replies,
        standing,
        sent: 0,
    };
    ensure!(
        init.protocol == PROTOCOL_VERSION && init.version == env!("CARGO_PKG_VERSION"),
        "incompatible watcher initialization"
    );
    crate::local_ipc::prepare_root(&init.runtime)?;
    let _ownership = airk_store::service::SourceWatchLease::acquire(&init.runtime)?;
    outgoing.send(Reply::Ready {
        service: init.service,
        worker: init.worker,
    })?;
    let activation: Command = commands.recv()?.context("watcher activation missing")?;
    ensure!(
        matches!(activation,Command::Activate {service,worker} if service==init.service && worker==init.worker),
        "watcher activation identity mismatch"
    );
    // No source traversal or native directory registration precedes activation.
    let mut watcher = SourceWatcher::new();
    watcher.read_remembered_with(read_remembered(init.runtime.clone()));
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    let mut test_hold = test_notice_hold::Hold::connect(&mut watcher)?;
    // Declared after the watcher, so that every return ends the watcher's
    // standing on the board and closes its replies before its adapter ends,
    // which can take seconds.
    let mut reply = outgoing;
    reply.send(Reply::Activated)?;
    let closing = Arc::new(AtomicBool::new(false));
    let reader_closing = closing.clone();
    let (sender, receiver) = mpsc::sync_channel(8);
    std::thread::Builder::new()
        .name("airk-watch-control".into())
        .spawn(move || {
            while let Ok(Some(command)) = commands.recv() {
                if sender.send(command).is_err() {
                    break;
                }
            }
            reader_closing.store(true, Ordering::Release);
        })?;
    let mut pending: Option<Pending> = None;
    let mut epochs: BTreeMap<
        airk_core::service::ProjectBinding,
        (u64, Option<airk_core::identity::Sha256Digest>, bool),
    > = BTreeMap::new();
    let mut missing = BTreeMap::new();
    let mut policy_fences = BTreeMap::new();
    let mut removal_registry = None;
    let mut failed_removals = BTreeSet::new();
    while !closing.load(Ordering::Acquire) {
        for _ in 0..32 {
            let command = match receiver.try_recv() {
                Ok(command) => command,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            };
            match command {
                Command::Checkpoint {
                    service,
                    worker,
                    operation_id,
                } => {
                    ensure!(
                        service == init.service && worker == init.worker && pending.is_none(),
                        "source checkpoint owner or binding changed"
                    );
                    // Nothing is watched from here on. Say so before the adapter
                    // ends, and send the receipts after.
                    watcher.retire_adapter();
                    report_continuity(&mut watcher, &mut reply)?;
                    reply.settle()?;
                    #[cfg(all(test, windows))]
                    adapter_fault::ending(&init);
                    watcher.end_retired();
                    let targets = watcher
                        .checkpoint_notices()?
                        .into_iter()
                        .map(|notice| protocol::CheckpointTarget {
                            project: notice.project,
                            configuration_epoch: notice.epoch,
                            sequence: notice.sequence,
                        })
                        .collect::<Vec<_>>();
                    for target in &targets {
                        reply.send(Reply::Event {
                            project: target.project,
                            configuration_epoch: target.configuration_epoch,
                            sequence: target.sequence,
                        })?;
                    }
                    reply.send(Reply::Checkpoint {
                        service,
                        worker,
                        operation_id,
                        targets,
                    })?;
                    return Ok(());
                }
                Command::FencePolicy {
                    service,
                    worker,
                    project,
                    operation_id,
                    nonce,
                } => {
                    ensure!(
                        service == init.service && worker == init.worker,
                        "policy watcher fence has a foreign native owner"
                    );
                    ensure!(
                        policy_fences.contains_key(&project) || policy_fences.len() < 1024,
                        "policy watcher fence capacity exhausted"
                    );
                    if let Some(existing) = policy_fences.get(&project) {
                        ensure!(
                            *existing == (operation_id, nonce),
                            "policy watcher fence changed"
                        );
                    }
                    policy_fences.insert(project, (operation_id, nonce));
                    watcher.fence_policy(project);
                    missing.remove(&project);
                    epochs.remove(&project);
                    if pending
                        .as_ref()
                        .is_some_and(|binding| binding.registration.binding == project)
                    {
                        pending = None;
                    }
                    // This synchronous owner turn has discarded its retained
                    // traversal plan before it acknowledges the exact fence.
                    reply.send(Reply::PolicyFenced {
                        service,
                        worker,
                        project,
                        operation_id,
                        nonce,
                    })?;
                }
                Command::ReleasePolicy {
                    service,
                    worker,
                    project,
                    operation_id,
                    nonce,
                } => {
                    ensure!(
                        service == init.service && worker == init.worker,
                        "policy watcher release has a foreign native owner"
                    );
                    if let Some(existing) = policy_fences.get(&project) {
                        ensure!(
                            *existing == (operation_id, nonce),
                            "policy watcher release changed"
                        );
                        policy_fences.remove(&project);
                    }
                    // No retained configuration is restored here. Only a new
                    // native registry observation may install another binding.
                    reply.send(Reply::PolicyReleased {
                        service,
                        worker,
                        project,
                        operation_id,
                        nonce,
                    })?;
                }
                Command::CleanupRemoved { project } => {
                    watcher.remove(project);
                    missing.remove(&project);
                    epochs.remove(&project);
                    // Full removal never resolves or enumerates the old source.
                    // A busy project lease or filesystem failure retains the durable
                    // guard; the next coordinator sweep resumes the same removal.
                    reply.send(cleanup_removed_project(
                        &init,
                        &mut removal_registry,
                        &mut failed_removals,
                        project,
                    ))?;
                }
                Command::CheckSource {
                    registration,
                    registration_epoch,
                    configuration_epoch,
                } => {
                    registration.validate()?;
                    let project = registration.binding;
                    if policy_fences.contains_key(&project) {
                        continue;
                    }
                    let stamp = (registration_epoch, configuration_epoch);
                    if confirmed_absent(std::path::Path::new(&registration.root)) {
                        let now = Instant::now();
                        if let Some((prior, since)) = missing.get(&project)
                            && *prior == stamp
                            && now.duration_since(*since) >= Duration::from_secs(10)
                        {
                            reply.send(Reply::MissingSource {
                                project,
                                registration_epoch,
                                configuration_epoch,
                            })?;
                            missing.remove(&project);
                        } else if missing
                            .get(&project)
                            .is_none_or(|(prior, _)| *prior != stamp)
                        {
                            ensure!(
                                missing.contains_key(&project) || missing.len() < 1024,
                                "missing-source probe capacity exhausted"
                            );
                            missing.insert(project, (stamp, now));
                        }
                    } else {
                        missing.remove(&project);
                    }
                }
                Command::Stop => return Ok(()),
                Command::Activate { .. } => anyhow::bail!("watcher already active"),
                Command::Begin {
                    registration,
                    configuration_epoch,
                    configuration_observed,
                    additional_roots,
                    digest,
                } => {
                    registration.validate()?;
                    ensure!(additional_roots <= 16, "watcher root count exceeds bound");
                    pending = Some(Pending {
                        registration,
                        epoch: configuration_epoch,
                        observed: configuration_observed,
                        expected: additional_roots,
                        digest,
                        roots: Vec::new(),
                    });
                }
                Command::Root {
                    project,
                    configuration_epoch,
                    path,
                } => {
                    let pending = pending.as_mut().context("watcher root has no binding")?;
                    ensure!(
                        pending.registration.binding == project
                            && pending.epoch == configuration_epoch
                            && pending.roots.len() < usize::from(pending.expected)
                            && !path.is_empty()
                            && path.len() <= 4096
                            && !path.chars().any(char::is_control),
                        "invalid watcher root frame"
                    );
                    pending.roots.push(path);
                }
                Command::Commit {
                    project,
                    configuration_epoch,
                } => {
                    let pending = pending.take().context("watcher commit has no binding")?;
                    ensure!(
                        pending.registration.binding == project
                            && pending.epoch == configuration_epoch
                            && pending.roots.len() == usize::from(pending.expected)
                            && protocol::binding_digest(
                                &pending.registration,
                                pending.epoch,
                                pending.observed,
                                &pending.roots
                            )? == pending.digest,
                        "watcher binding digest or identity mismatch"
                    );
                    if policy_fences.contains_key(&project) {
                        continue;
                    }
                    if epochs
                        .get(&project)
                        .is_some_and(|(epoch, _, _)| *epoch > configuration_epoch)
                    {
                        continue;
                    }
                    ensure!(
                        epochs.contains_key(&project) || epochs.len() < 1024,
                        "watcher project epoch capacity exhausted"
                    );
                    if let Some((epoch, digest, installed)) = epochs.get(&project)
                        && *epoch == configuration_epoch
                    {
                        ensure!(
                            *digest == Some(pending.digest),
                            "watcher configuration changed without a new epoch"
                        );
                        if *installed {
                            continue;
                        }
                    }
                    let digest = pending.digest;
                    // Source policy is native catalog authority, not a source
                    // root supplied by the watcher protocol. An unreadable or
                    // changed binding leaves traversal explicitly unqualified.
                    let policy = (|| -> Result<_> {
                        let registry = airk_store::service::registry::ServiceRegistry::open(
                            &init.runtime,
                            init.service,
                        )?;
                        Ok((
                            source_policy(&registry, project)?,
                            registry.remembered_folders(project)?,
                        ))
                    })();
                    let installed = install_policy_observation(&mut watcher, pending, policy)?;
                    epochs.insert(project, (configuration_epoch, Some(digest), installed));
                }
                Command::Remove {
                    project,
                    configuration_epoch,
                } => {
                    if epochs
                        .get(&project)
                        .is_none_or(|(epoch, _, _)| *epoch <= configuration_epoch)
                    {
                        ensure!(
                            epochs.contains_key(&project) || epochs.len() < 1024,
                            "watcher project epoch capacity exhausted"
                        );
                        epochs.insert(project, (configuration_epoch, None, false));
                        watcher.remove(project);
                    }
                }
                Command::Acknowledge {
                    project,
                    configuration_epoch,
                    sequence,
                } => watcher.acknowledge(project, configuration_epoch, sequence),
                Command::Close { project, job } => watcher.close(project, job),
            }
        }
        // A policy fence or a missing policy gave the adapter up. Every folder
        // it served is shown on the board as no longer watched before it ends.
        if watcher.retired() {
            report_continuity(&mut watcher, &mut reply)?;
            reply.settle()?;
            #[cfg(all(test, windows))]
            adapter_fault::ending(&init);
            watcher.end_retired();
        }
        #[cfg(all(test, windows))]
        adapter_fault::turn(&init, &watcher);
        if let Err(error) = watcher.poll() {
            // Ending the watcher's standing withdraws everything that it vouched
            // for. Ending its adapter can take seconds, so that comes second.
            drop(reply);
            return Err(error);
        }
        for observation in watcher.observations(16) {
            reply.send(Reply::Observation {
                project: observation.project,
                configuration_epoch: observation.epoch,
                native_roots: observation.native_roots,
                backend: observation.backend,
                failure: observation.failure,
                traversal: observation.traversal,
            })?;
        }
        for event in watcher.notices(16)? {
            reply.send(Reply::Event {
                project: event.project,
                configuration_epoch: event.epoch,
                sequence: event.sequence,
            })?;
        }
        report_continuity(&mut watcher, &mut reply)?;
        let (directories, projects) = watcher.counts();
        reply.send(Reply::Pulse {
            watched_directories: directories,
            projects,
            pending_events: watcher.pending_count(),
            emptied_ms: watcher.emptied().and_then(clock_ms),
        })?;
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        if let Some(hold) = &mut test_hold {
            hold.after_pulse(&reply, watcher.emptied())?;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

/// Send every change of a folder's continuity since the last report.
fn report_continuity(watcher: &mut SourceWatcher, reply: &mut Outgoing) -> Result<()> {
    for update in watcher.continuity_updates(1024) {
        reply.send(Reply::Continuity {
            project: update.project,
            configuration_epoch: update.epoch,
            continuity: update.continuity,
        })?;
    }
    Ok(())
}

/// A missing leaf under an accessible, canonical parent is positive evidence.
/// An absent drive/ancestor, denied access, redirected parent or replacement file
/// is unavailable instead. No source content is opened and nothing is created.
fn confirmed_absent(root: &std::path::Path) -> bool {
    use std::{fs, io::ErrorKind};
    if !matches!(fs::symlink_metadata(root), Err(error) if error.kind() == ErrorKind::NotFound) {
        return false;
    }
    let Some(parent) = root.parent() else {
        return false;
    };
    parent
        .canonicalize()
        .is_ok_and(|canonical| canonical == parent)
        && fs::read_dir(parent).is_ok()
}

#[cfg(test)]
mod missing_source_tests {
    use super::*;
    #[test]
    fn only_missing_leaf_with_accessible_parent_is_confirmed() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let parent = owner.path().canonicalize()?;
        let root = parent.join("source");
        assert!(confirmed_absent(&root));
        std::fs::create_dir(&root)?;
        assert!(!confirmed_absent(&root));
        std::fs::remove_dir(&root)?;
        assert!(confirmed_absent(&root));
        assert!(!confirmed_absent(&root.join("nested")));
        std::fs::write(&root, b"preserved replacement")?;
        assert!(!confirmed_absent(&root));
        assert_eq!(std::fs::read(&root)?, b"preserved replacement");
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn redirected_parent_does_not_confirm_deletion() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let parent = owner.path().canonicalize()?;
        std::os::unix::fs::symlink(&parent, parent.join("alias"))?;
        assert!(!confirmed_absent(&parent.join("alias/missing")));
        Ok(())
    }
}

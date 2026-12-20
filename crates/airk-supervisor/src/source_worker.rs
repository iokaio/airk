// SPDX-License-Identifier: Apache-2.0
//! Read-only directory notifications in a separately supervised lightweight process.
use crate::{
    source_protocol::{self as protocol, Command, Reply},
    worker_scope::Residency,
    worker_transport::{FrameSink, FrameSource, StdinFrames, StdoutFrames},
};
use airk_core::service::{PROTOCOL_VERSION, ProjectBinding};
use airk_kernel::source_watch::{Binding, SourceWatcher};
use airk_store::service::registry::{ServiceRegistry, source_scope_retryable};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, LazyLock, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

static OWNERSHIP: OnceLock<airk_store::service::SourceWatchLease> = OnceLock::new();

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

fn install_policy_observation(
    watcher: &mut SourceWatcher,
    pending: Pending,
    policy: Result<Option<airk_core::source_policy::SourcePolicy>>,
) -> Result<bool> {
    // Unknown policy is not a successful legacy/no-policy observation. The
    // Kernel's unobserved-binding boundary removes traversal and publishes an
    // explicit MetadataUnavailable observation without opening source inputs.
    let (configuration_observed, source_policy) = match policy {
        Ok(policy) => (pending.observed, policy),
        Err(_) => (false, None),
    };
    watcher.install(Binding {
        registration: pending.registration,
        epoch: pending.epoch,
        configuration_observed,
        additional_roots: pending.roots,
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

pub fn run() -> Result<()> {
    let mut commands = StdinFrames;
    let init: protocol::Init = FrameSource::<protocol::Init>::recv(&mut commands)?
        .context("watcher initialization missing")?;
    serve(
        init,
        Box::new(commands),
        Box::new(StdoutFrames),
        Residency::Process,
    )
}

/// The one source watcher over either control carrier. Its watch lease lives
/// for the process, or, in process, until this function returns.
pub(crate) fn serve(
    init: protocol::Init,
    mut commands: Box<dyn FrameSource<Command>>,
    mut replies: Box<dyn FrameSink<Reply>>,
    residency: Residency,
) -> Result<()> {
    let mut reply = |reply: Reply| -> Result<()> { Ok(replies.send(reply)?) };
    ensure!(
        init.protocol == PROTOCOL_VERSION && init.version == env!("CARGO_PKG_VERSION"),
        "incompatible watcher initialization"
    );
    crate::local_ipc::prepare_root(&init.runtime)?;
    let ownership = airk_store::service::SourceWatchLease::acquire(&init.runtime)?;
    let _ownership = match residency {
        Residency::Process => {
            OWNERSHIP
                .set(ownership)
                .map_err(|_| anyhow::anyhow!("watcher ownership already established"))?;
            None
        }
        Residency::Service(_) => Some(ownership),
    };
    reply(Reply::Ready {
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
    reply(Reply::Activated)?;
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
                        reply(Reply::Event {
                            project: target.project,
                            configuration_epoch: target.configuration_epoch,
                            sequence: target.sequence,
                        })?;
                    }
                    reply(Reply::Checkpoint {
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
                    reply(Reply::PolicyFenced {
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
                    reply(Reply::PolicyReleased {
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
                    reply(cleanup_removed_project(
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
                            reply(Reply::MissingSource {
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
                        source_policy(&registry, project)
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
        watcher.poll()?;
        for observation in watcher.observations(16) {
            reply(Reply::Observation {
                project: observation.project,
                configuration_epoch: observation.epoch,
                native_roots: observation.native_roots,
                backend: observation.backend,
                failure: observation.failure,
                traversal: observation.traversal,
            })?;
        }
        for event in watcher.notices(16)? {
            reply(Reply::Event {
                project: event.project,
                configuration_epoch: event.epoch,
                sequence: event.sequence,
            })?;
        }
        for update in watcher.continuity_updates(1024) {
            reply(Reply::Continuity {
                project: update.project,
                configuration_epoch: update.epoch,
                continuity: update.continuity,
            })?;
        }
        let (directories, projects) = watcher.counts();
        reply(Reply::Pulse {
            watched_directories: directories,
            projects,
            pending_events: watcher.pending_count(),
            emptied_ms: watcher.emptied().and_then(clock_ms),
        })?;
        std::thread::sleep(Duration::from_millis(250));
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

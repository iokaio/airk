// SPDX-License-Identifier: Apache-2.0
//! Private upgrade admission and native committed-boundary observations.
use super::*;
use airk_host::checkpoint_fence::{FENCE, Fence, FenceOrigin, fence};
// The packet format and the installer's fence writer/remover moved to
// `checkpoint_packet` (split step 2b); these paths keep their callers.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service_checkpoint::{CheckpointState, UpgradeCheckpointObservation},
};
#[cfg(test)]
use airk_host::checkpoint_fence::bytes;
use airk_host::checkpoint_packet::immutable;
#[cfg(test)]
pub(crate) use airk_host::checkpoint_packet::{MAX_PACKET, arm_recovery};
pub(crate) use airk_host::checkpoint_packet::{
    Packet, packet_digest, packet_name, read_packet, settle,
};
use airk_store::service::registry::checkpoint as store;
use anyhow::Context;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::SystemTime,
};

/// The legacy activator allows 180 seconds to prepare, then needs time to
/// stop the verified predecessor. This bound is never extended by polling.
const RUNNING_FENCE_LIMIT: Duration = Duration::from_secs(300);
/// The legacy activator has separate startup, probe, drain and release
/// timeouts. Give the recovery resident a fresh allowance on each start.
const RECOVERY_FENCE_LIMIT: Duration = Duration::from_secs(600);

fn prepared_fence_expired(control: &Path, saved: &Fence, now: SystemTime) -> Result<bool> {
    if saved.origin != FenceOrigin::RunningService {
        return Ok(false);
    }
    let written = match std::fs::metadata(control.join(FENCE)) {
        Ok(metadata) => metadata.modified()?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    Ok(now
        .duration_since(written)
        .is_ok_and(|age| age >= RUNNING_FENCE_LIMIT))
}

#[derive(Debug)]
pub(super) struct LeaseExpired;

impl std::error::Error for LeaseExpired {}

impl std::fmt::Display for LeaseExpired {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the legacy upgrade checkpoint expired")
    }
}

/// A restarted original image can recover its own abandoned preparation.
/// The installer still owns settlement for a different executable.
pub(super) fn recover_expired_predecessor(
    control: &Path,
    now: SystemTime,
    execution: impl FnOnce() -> Result<String>,
) -> Result<()> {
    if let Some(saved) = fence(control)?
        && prepared_fence_expired(control, &saved, now)?
        && saved.execution_sha256.to_string() == execution()?
    {
        settle(control, saved.operation_id)?;
    }
    Ok(())
}

pub(crate) struct Coordinator {
    control: PathBuf,
    /// Whether the service has decided to end because nothing needs it. The
    /// decision and every admission hold this lock, so what was admitted before
    /// the decision prevents it, and nothing is admitted after it.
    ended: Mutex<bool>,
    active: AtomicUsize,
    /// Open HTTP connections.
    connected: AtomicUsize,
    transition: Mutex<()>,
    observation: tokio::sync::Mutex<()>,
    closed: AtomicBool,
    cached_fence: Mutex<Option<Fence>>,
    started: Instant,
    running_deadline: Mutex<Option<Instant>>,
}
pub(crate) struct AdmissionGuard(Arc<Coordinator>);
impl Drop for AdmissionGuard {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::AcqRel);
    }
}
/// One open HTTP connection. While it exists, the service does not end by itself.
pub(crate) struct ConnectionGuard(Arc<Coordinator>);
impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.connected.fetch_sub(1, Ordering::AcqRel);
    }
}
impl Coordinator {
    pub(crate) fn new(control: &Path, started: Instant) -> Result<Self> {
        let control = control.canonicalize()?;
        let saved = fence(&control)?;
        Ok(Self {
            control,
            ended: Mutex::new(false),
            active: AtomicUsize::new(0),
            connected: AtomicUsize::new(0),
            transition: Mutex::new(()),
            observation: tokio::sync::Mutex::new(()),
            closed: AtomicBool::new(saved.is_some()),
            cached_fence: Mutex::new(saved),
            started,
            running_deadline: Mutex::new(None),
        })
    }
    pub(crate) fn admission_closed(&self) -> Result<bool> {
        Ok(self.closed.load(Ordering::Acquire))
    }
    /// An expired preparer drains and starts with fresh supervisors. A
    /// recovery resident exits and leaves the fence for the installer.
    pub(super) fn expire_fence(
        &self,
        execution: &str,
        now: Instant,
        wall_time: SystemTime,
    ) -> Result<Option<bool>> {
        let _transition = self
            .transition
            .lock()
            .map_err(|_| anyhow::anyhow!("checkpoint transition unavailable"))?;
        let mut cached = self
            .cached_fence
            .lock()
            .map_err(|_| anyhow::anyhow!("checkpoint admission state unavailable"))?;
        let Some(saved) = cached.as_ref() else {
            return Ok(None);
        };
        let restart = saved.origin == FenceOrigin::RunningService
            && saved.execution_sha256.to_string() == execution;
        let elapsed = if restart {
            let deadline = self
                .running_deadline
                .lock()
                .map_err(|_| anyhow::anyhow!("checkpoint lease unavailable"))?
                .unwrap_or(self.started + RUNNING_FENCE_LIMIT);
            now >= deadline || prepared_fence_expired(&self.control, saved, wall_time)?
        } else {
            now >= self.started + RECOVERY_FENCE_LIMIT
        };
        if !elapsed {
            return Ok(None);
        }
        if restart {
            settle(&self.control, saved.operation_id)?;
            *cached = None;
        }
        self.end_when(|| true);
        Ok(Some(restart))
    }

    pub(crate) fn active_requests(&self) -> usize {
        self.active.load(Ordering::Acquire)
    }
    pub(crate) fn open_connections(&self) -> usize {
        self.connected.load(Ordering::Acquire)
    }
    /// Admit an HTTP connection, also while an update closes the admission of
    /// requests: it then gets the refusal of its request.
    pub(crate) fn connect(self: &Arc<Self>) -> Result<ConnectionGuard> {
        let _open = self.open()?;
        self.connected.fetch_add(1, Ordering::AcqRel);
        Ok(ConnectionGuard(self.clone()))
    }
    /// Decide that the service ends by itself, when `idle` still holds now.
    /// `idle` admits nothing itself.
    pub(super) fn end_when(&self, idle: impl FnOnce() -> bool) -> bool {
        let Ok(mut ended) = self.ended.lock() else {
            return false;
        };
        *ended = *ended || idle();
        *ended
    }
    fn open(&self) -> Result<std::sync::MutexGuard<'_, bool>> {
        let ended = self
            .ended
            .lock()
            .map_err(|_| anyhow::anyhow!("service admission unavailable"))?;
        ensure!(!*ended, "service_ending");
        Ok(ended)
    }
    pub(super) fn recovery_probe(&self, instance: Incarnation) -> Result<bool> {
        Ok(self
            .cached_fence
            .lock()
            .map_err(|_| anyhow::anyhow!("checkpoint admission state unavailable"))?
            .as_ref()
            .is_some_and(|saved| saved.service_instance != Some(instance)))
    }
    pub(super) fn validate_recovery(
        &self,
        state: &State,
        operation: Incarnation,
    ) -> Result<ControlResponse> {
        let saved = fence(&self.control)?.context("upgrade recovery fence missing")?;
        ensure!(
            saved.operation_id == operation
                && saved.service_instance != Some(state.instance)
                && saved.candidate_execution_sha256.to_string() == state.executable_sha256,
            "upgrade recovery candidate identity changed"
        );
        let snapshot = store::snapshot(&self.control)?;
        ensure!(
            snapshot.unfinished.is_empty(),
            "upgrade recovery found unresolved accepted work"
        );
        Ok(ControlResponse::UpgradeRecoveryReady {
            operation_id: operation,
            service_instance: state.instance,
            execution_sha256: state.executable_sha256.parse()?,
            namespace: snapshot.namespace,
        })
    }
    pub(crate) fn admit(self: &Arc<Self>) -> Result<AdmissionGuard> {
        ensure!(!self.admission_closed()?, "runtime_upgrade_in_progress");
        let open = self.open()?;
        self.active.fetch_add(1, Ordering::AcqRel);
        drop(open);
        let guard = AdmissionGuard(self.clone());
        ensure!(!self.admission_closed()?, "runtime_upgrade_in_progress");
        Ok(guard)
    }
    pub(super) async fn prepare(
        self: &Arc<Self>,
        state: Arc<State>,
        operation_id: Incarnation,
        candidate: Sha256Digest,
    ) -> Result<()> {
        let owner = self.clone();
        tokio::task::spawn_blocking(move || {
            owner.prepare_blocking(&state, operation_id, candidate)
        })
        .await??;
        Ok(())
    }
    fn prepare_blocking(
        &self,
        state: &State,
        operation_id: Incarnation,
        candidate: Sha256Digest,
    ) -> Result<()> {
        let _transition = self
            .transition
            .lock()
            .map_err(|_| anyhow::anyhow!("checkpoint transition unavailable"))?;
        let _open = self.open()?;
        let next = Fence {
            schema: 1,
            control: self.control.clone(),
            operation_id,
            service_instance: Some(state.instance),
            origin: FenceOrigin::RunningService,
            execution_sha256: state.executable_sha256.parse()?,
            candidate_execution_sha256: candidate,
        };
        if let Some(saved) = fence(&self.control)? {
            ensure!(
                serde_json::to_vec(&saved)? == serde_json::to_vec(&next)?,
                "another checkpoint operation or service owns admission"
            );
        } else {
            immutable(&self.control, FENCE, &serde_json::to_vec(&next)?)?;
            *self
                .running_deadline
                .lock()
                .map_err(|_| anyhow::anyhow!("checkpoint lease unavailable"))? =
                Some(Instant::now() + RUNNING_FENCE_LIMIT);
        }
        *self
            .cached_fence
            .lock()
            .map_err(|_| anyhow::anyhow!("checkpoint admission state unavailable"))? = Some(next);
        self.closed.store(true, Ordering::Release);
        state
            .policy
            .lock()
            .map_err(|_| anyhow::anyhow!("service policy unavailable"))?
            .pause_evidence();
        state.sources.begin_checkpoint(operation_id)?;
        state.supervisor.begin_checkpoint();
        Ok(())
    }
    pub(super) async fn release(
        self: &Arc<Self>,
        state: Arc<State>,
        operation: Incarnation,
    ) -> Result<()> {
        let owner = self.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            owner.release_verified(state.instance, operation, || {
                let current = std::env::current_exe()?.canonicalize()?;
                let payload = airk_host::runtime_pair::payload_root(&current)?;
                let identity = payload
                    .file_name()
                    .and_then(|name| name.to_str())
                    .context("admission release runtime identity missing")?;
                let runtimes = payload
                    .parent()
                    .context("admission release runtime parent missing")?;
                ensure!(
                    runtimes.file_name().is_some_and(|name| name == "runtimes"),
                    "admission release is not an installed runtime"
                );
                let install = runtimes
                    .parent()
                    .context("admission release install root missing")?;
                airk_installer::runtime_install::verify_admission_release(
                    install,
                    &owner.control,
                    operation,
                    identity,
                )
            })?;
            drop(state); // Retain the real native owner through durable release.
            Ok(())
        })
        .await??;
        Ok(())
    }

    fn release_verified(
        &self,
        instance: Incarnation,
        operation: Incarnation,
        verify: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let _transition = self
            .transition
            .lock()
            .map_err(|_| anyhow::anyhow!("checkpoint release unavailable"))?;
        let mut cached = self
            .cached_fence
            .lock()
            .map_err(|_| anyhow::anyhow!("checkpoint admission state unavailable"))?;
        if let Some(saved) = cached.as_ref() {
            ensure!(
                saved.operation_id == operation,
                "another checkpoint owns admission release"
            );
            ensure!(
                saved.service_instance != Some(instance),
                "checkpoint-prepared owner must restart before reopening sealed source and provider admission"
            );
        }
        verify()?;
        settle(&self.control, operation)?;
        *cached = None;
        *self
            .running_deadline
            .lock()
            .map_err(|_| anyhow::anyhow!("checkpoint lease unavailable"))? = None;
        self.closed.store(false, Ordering::Release);
        Ok(())
    }
    pub(super) fn prepared(
        &self,
        state: &State,
        operation_id: Incarnation,
    ) -> Result<UpgradeCheckpointObservation> {
        let saved = fence(&self.control)?.context("checkpoint fence missing")?;
        ensure!(
            saved.operation_id == operation_id && saved.service_instance == Some(state.instance),
            "checkpoint preparation owner changed"
        );
        Ok(UpgradeCheckpointObservation {
            schema: 2,
            operation_id,
            service_instance: state.instance,
            execution_sha256: saved.execution_sha256,
            candidate_execution_sha256: saved.candidate_execution_sha256,
            state: CheckpointState::Pending,
            pending_operations: None,
            sealed_workers: 0,
            state_sha256: None,
            native_packet_sha256: None,
            provider: None,
            blocked_code: Some("checkpoint_prepared".into()),
            blocked_details: None,
        })
    }
    pub(super) async fn observe(
        &self,
        state: &State,
        operation_id: Incarnation,
    ) -> Result<UpgradeCheckpointObservation> {
        let _observation = self.observation.lock().await;
        let saved = fence(&self.control)?.context("checkpoint has not been prepared")?;
        ensure!(
            saved.operation_id == operation_id
                && saved.service_instance == Some(state.instance)
                && saved.execution_sha256.to_string() == state.executable_sha256,
            "checkpoint observation crossed its service owner"
        );
        let mut observation = UpgradeCheckpointObservation {
            schema: 2,
            operation_id,
            service_instance: state.instance,
            execution_sha256: saved.execution_sha256,
            candidate_execution_sha256: saved.candidate_execution_sha256,
            state: CheckpointState::Pending,
            pending_operations: None,
            sealed_workers: 0,
            state_sha256: None,
            native_packet_sha256: None,
            provider: None,
            blocked_code: None,
            blocked_details: None,
        };
        let packet_path = self.control.join(packet_name(operation_id));
        if packet_path.try_exists()? {
            let digest = packet_digest(&self.control, operation_id)?;
            let packet = read_packet(&self.control, operation_id, digest)?;
            ensure!(
                packet.service_instance == state.instance
                    && packet.execution_sha256 == saved.execution_sha256
                    && packet.candidate_execution_sha256 == saved.candidate_execution_sha256,
                "saved checkpoint packet changed service binding"
            );
            observation.state = CheckpointState::Ready;
            observation.pending_operations = Some(0);
            observation.state_sha256 = Some(packet.state.digest()?);
            observation.native_packet_sha256 = Some(digest);
            observation.sealed_workers = packet.workers.len();
            observation.validate()?;
            return Ok(observation);
        }
        let active_requests = self.active.load(Ordering::Acquire);
        let management_can_idle_exit = state.management.can_idle_exit();
        let source_admission_observed = state.sources.checkpoint_admission_observed();
        if active_requests != 0 || !management_can_idle_exit || !source_admission_observed {
            observation.blocked_code =
                Some("accepted_metadata_or_source_coordination_pending".into());
            observation.blocked_details = Some(
                serde_json::json!({
                    "active_requests": active_requests,
                    "management_can_idle_exit": management_can_idle_exit,
                    "source_admission_observed": source_admission_observed,
                })
                .to_string(),
            );
            return Ok(observation);
        }
        let workers = match state
            .supervisor
            .observe_checkpoint(operation_id, false)
            .await
        {
            Ok(workers) => workers,
            Err(error)
                if error
                    .is::<airk_supervisor::project_supervisor::CheckpointResourcesPending>() =>
            {
                observation.blocked_code = Some("checkpoint_predecessor_resources_pending".into());
                return Ok(observation);
            }
            Err(error) => return Err(error),
        };
        if workers.iter().any(|worker| !worker.durable_boundary) {
            observation.blocked_code = Some("accepted_native_work_pending".into());
            return Ok(observation);
        }
        let snapshot = match store::snapshot(&self.control) {
            Ok(snapshot) => snapshot,
            Err(error) if store::is_read_contention(&error) => {
                observation.blocked_code = Some("checkpoint_committed_state_read_busy".into());
                return Ok(observation);
            }
            Err(error) => return Err(error),
        };
        observation.pending_operations = Some(snapshot.unfinished.len());
        if !snapshot.unfinished.is_empty() {
            observation.blocked_code = Some("accepted_native_work_pending".into());
            return Ok(observation);
        }
        state.sources.seal_checkpoint(operation_id)?;
        let source = match state.sources.checkpoint_result() {
            Ok(Some(source)) if state.sources.checkpoint_observed() => source,
            Ok(_) => {
                observation.blocked_code = Some("native_source_checkpoint_barrier_pending".into());
                return Ok(observation);
            }
            Err(error) => {
                observation.blocked_code = Some("native_source_checkpoint_barrier_failed".into());
                observation.blocked_details =
                    Some(format!("{error:#}").chars().take(2048).collect());
                return Ok(observation);
            }
        };
        source.validate()?;
        ensure!(
            source.operation_id == operation_id && source.service == state.instance,
            "source checkpoint receipt crossed owner"
        );
        state.management.begin_checkpoint_freeze();
        if !state.management.checkpoint_observed() {
            observation.blocked_code = Some("native_metadata_checkpoint_ack_pending".into());
            return Ok(observation);
        }
        let workers = state
            .supervisor
            .observe_checkpoint(operation_id, true)
            .await?;
        if workers
            .iter()
            .any(|worker| !worker.sealed || !worker.durable_boundary)
        {
            observation.blocked_code = Some("native_worker_checkpoint_ack_pending".into());
            return Ok(observation);
        }
        observation.sealed_workers = workers.len();
        let snapshot = store::snapshot(&self.control)?;
        ensure!(
            snapshot.unfinished.is_empty(),
            "new durable work appeared after worker checkpoint seal"
        );
        let state_digest = snapshot.digest()?;
        let packet = Packet {
            schema: 2,
            captured_unix_ms: u64::try_from(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_millis(),
            )?,
            operation_id,
            service_instance: state.instance,
            execution_sha256: saved.execution_sha256,
            candidate_execution_sha256: saved.candidate_execution_sha256,
            state: snapshot,
            workers,
            source,
            provider: None,
        };
        let packet_bytes = serde_json::to_vec(&packet)?;
        immutable(&self.control, &packet_name(operation_id), &packet_bytes)?;
        observation.state = CheckpointState::Ready;
        observation.state_sha256 = Some(state_digest);
        observation.native_packet_sha256 = Some(packet_digest(&self.control, operation_id)?);
        observation.validate()?;
        Ok(observation)
    }
}

#[cfg(test)]
mod tests;

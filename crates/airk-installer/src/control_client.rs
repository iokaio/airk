// SPDX-License-Identifier: Apache-2.0
//! Client side of the native service control transport: versioned and
//! instance-checked control requests and the installer's initialized probe.
use crate::ipc::control::{
    registry_busy_retry, registry_busy_retry_until, request_deadline, request_once,
    request_once_before,
};
use airk_core::service::{ControlMethod, ControlResponse};
use anyhow::{Context, Result, ensure};
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Sets its flag when dropped, so a request that is dropped or times out ends the blocking work
/// it started.
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Run a blocking check on the blocking pool, never on an async worker, under `deadline`. The
/// check receives a flag that is set when this future is dropped or the deadline passes; a
/// registry busy wait observes it at its next callback.
async fn off_worker<F>(deadline: tokio::time::Instant, check: F) -> Result<()>
where
    F: FnOnce(Arc<AtomicBool>) -> Result<()> + Send + 'static,
{
    let cancel = Arc::new(AtomicBool::new(false));
    let _cancel_on_drop = CancelOnDrop(cancel.clone());
    let task = tokio::task::spawn_blocking(move || check(cancel));
    tokio::time::timeout_at(deadline, task)
        .await
        .context("baseline check deadline exceeded")?
        .context("baseline check task failed")?
}

/// The installed-state baseline check for `root`, sharing the request's absolute deadline.
async fn baseline(root: &Path, deadline: tokio::time::Instant) -> Result<()> {
    let root = root.to_path_buf();
    let until = deadline.into_std();
    off_worker(deadline, move |cancel| {
        crate::runtime_install::require_baseline_control(&root, Some(until), Some(cancel))
    })
    .await
}

/// Reserve time for dispatch when a saved-metadata check meets a SQLite writer.
async fn observation_baseline(
    root: &Path,
    method: &ControlMethod,
    deadline: tokio::time::Instant,
) -> Result<Option<ControlResponse>> {
    if !method.is_registry_observation() {
        baseline(root, deadline).await?;
        return Ok(None);
    }
    let check_deadline =
        deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(1));
    match baseline(root, check_deadline).await {
        Ok(()) => Ok(None),
        Err(error)
            if error.is::<tokio::time::error::Elapsed>()
                || airk_store::service::registry::source_scope_retryable(&error) =>
        {
            Ok(Some(ControlResponse::registry_busy()))
        }
        Err(error) => Err(error),
    }
}

pub async fn request(root: &Path, method: ControlMethod) -> Result<ControlResponse> {
    request_for_version(root, method, env!("CARGO_PKG_VERSION")).await
}

pub async fn request_for_version(
    root: &Path,
    method: ControlMethod,
    version: &str,
) -> Result<ControlResponse> {
    request_scoped(root, method, version, None).await
}
pub async fn request_for_instance(
    root: &Path,
    method: ControlMethod,
    expected: airk_core::identity::Incarnation,
) -> Result<ControlResponse> {
    request_scoped(root, method, env!("CARGO_PKG_VERSION"), Some(expected)).await
}
pub async fn request_for_version_and_instance(
    root: &Path,
    method: ControlMethod,
    version: &str,
    expected: airk_core::identity::Incarnation,
) -> Result<ControlResponse> {
    request_scoped(root, method, version, Some(expected)).await
}
/// Native optional work is never replayed after an uncertain dispatch.
pub async fn request_for_version_and_instance_once(
    root: &Path,
    method: ControlMethod,
    version: &str,
    expected: airk_core::identity::Incarnation,
) -> Result<ControlResponse> {
    let deadline = request_deadline(&method)?;
    if let Some(refusal) = observation_baseline(root, &method, deadline).await? {
        return Ok(refusal);
    }
    request_once_before(root, method, version, Some(expected), deadline).await
}
pub fn prebaseline_metadata_method(method: &ControlMethod) -> Result<bool> {
    let encoded = serde_json::to_value(method)?;
    let name = encoded
        .as_str()
        .or_else(|| {
            encoded
                .as_object()
                .and_then(|object| object.keys().next().map(String::as_str))
        })
        .unwrap_or("");
    Ok(matches!(
        name,
        "health" | "shutdown" | "resources" | "projects" | "inactive_projects" | "service_events"
    ))
}

async fn request_scoped(
    root: &Path,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<airk_core::identity::Incarnation>,
) -> Result<ControlResponse> {
    // registry_busy means either an unaccepted metadata queue entry or a
    // classified read-only contention failure. Retain every request identity;
    // uncertain outcomes and other refusals never enter this retry contract.
    if prebaseline_metadata_method(&method)? {
        return registry_busy_retry(|| {
            request_once(root, method.clone(), version, expected_instance)
        })
        .await;
    }
    // One absolute deadline covers the baseline check and the request itself.
    let deadline = request_deadline(&method)?;
    if let Some(refusal) = observation_baseline(root, &method, deadline).await? {
        return Ok(refusal);
    }
    registry_busy_retry_until(Some(deadline), || {
        request_once_before(root, method.clone(), version, expected_instance, deadline)
    })
    .await
}

/// This transport accepts only the opaque installer proof and a fixed read.
/// Ordinary RequestEpoch, source reads and enrollment retain their baseline gate.
pub(crate) async fn request_initialized_probe(
    permit: &crate::runtime_install::InitializedProbe,
) -> Result<ControlResponse> {
    let (control, version, instance, namespace) = permit.request_identity()?;
    let response = registry_busy_retry(|| {
        request_once(
            control,
            ControlMethod::RequestEpoch,
            version,
            Some(instance),
        )
    })
    .await?;
    ensure!(
        matches!(&response, ControlResponse::RequestEpoch { namespace: observed, .. } if *observed == namespace),
        "clean-break bootstrap registry differs from initialized namespace"
    );
    Ok(response)
}

#[cfg(test)]
mod off_worker_tests {
    use super::*;

    /// A blocking check that only ends when cancelled does not hold the single async worker: the
    /// deadline still fires, and the check observes the cancellation.
    #[test]
    fn an_expired_baseline_check_is_cancelled_without_blocking_the_worker() -> Result<()> {
        let (observed, cancelled) = std::sync::mpsc::channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let result = runtime.block_on(async {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(100);
            off_worker(deadline, move |cancel| {
                while !cancel.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
                let _ = observed.send(());
                Ok(())
            })
            .await
        });
        assert!(result.is_err(), "an expired check reported success");
        cancelled.recv_timeout(std::time::Duration::from_secs(10))?;
        Ok(())
    }
}

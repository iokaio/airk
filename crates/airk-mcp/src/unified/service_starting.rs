// SPDX-License-Identifier: Apache-2.0
//! The typed "service starting" status of a scoped status read (decision of
//! 6 December 2026, recorded in the project_client CONTRACT and docs/mcp.md).
//!
//! A scoped status read whose setup or observation deadline expires while the
//! service itself reports an uptime inside the startup window is a successful
//! status that says the service is starting. It observes no index: readiness
//! is unknown and publication, files and chunks are null. Every typed native
//! refusal, and every deadline outside the window or with an unknown uptime,
//! keeps its existing refusal.
use crate::remote::{ScopedScope, ServiceStartup};
use serde_json::{Value, json};

/// The first five minutes after the service process starts. The 1.9 gate
/// observed the model helper becoming ready 78 s (1.8.220) and 153 s
/// (1.8.219) after start.
pub const STARTUP_WINDOW_MS: u64 = 300_000;
/// How long a status read waits for the service's own health reply.
pub(crate) const STARTUP_PROBE: std::time::Duration = std::time::Duration::from_millis(500);
pub const SERVICE_STARTING: &str = "service_starting";

/// The status body, or `None` when the uptime is outside the window.
pub fn status(scope: &ScopedScope, stage: &str, startup: ServiceStartup) -> Option<Value> {
    if startup.uptime_ms >= STARTUP_WINDOW_MS {
        return None;
    }
    Some(super::success(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "health": "unknown",
        "index_state": "unknown",
        "publication": null,
        "files": null,
        "chunks": null,
        "requested_scope": {"confirmed": false, "selection": scope.requested()},
        "index_error": {
            "code": SERVICE_STARTING,
            "stage": stage,
            "retryable": true,
            "message": "The AIRK service is starting, so index readiness is not observed yet. Check status again shortly.",
            "warm_up": {"uptime_ms": startup.uptime_ms, "startup_window_ms": STARTUP_WINDOW_MS},
        },
    })))
}

/// A deadline expired at `stage`: report starting when the service says it
/// started inside the window, otherwise return the existing refusal.
pub(crate) async fn or_refusal(
    backend: &dyn crate::remote::RemoteTools,
    scope: &ScopedScope,
    stage: &str,
    refusal: Value,
) -> Value {
    tokio::time::timeout(STARTUP_PROBE, backend.service_startup())
        .await
        .ok()
        .flatten()
        .and_then(|startup| status(scope, stage, startup))
        .unwrap_or(refusal)
}

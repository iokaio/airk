// SPDX-License-Identifier: Apache-2.0
//! The typed "service starting" status of a scoped status read (decision of
//! 6 December 2026, recorded in the project_client CONTRACT and docs/product/interfaces/mcp.md).
//!
//! A scoped status read whose observation deadline expires after it was
//! dispatched on a connection, while that connection's service incarnation
//! reports an uptime inside the startup window, is a successful status that
//! says the service is starting. It observes no index: readiness is unknown
//! and publication, files and chunks are null. A setup deadline (no
//! connection of the request's own), every typed native refusal, and every
//! deadline outside the window or with an unknown uptime keep the existing
//! refusal.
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

/// The observation deadline expired. Probe only the incarnation this same
/// request was dispatched on; without one, send nothing and keep the refusal.
pub(crate) async fn or_refusal(
    backend: &dyn crate::remote::RemoteTools,
    scope: &ScopedScope,
    dispatched: Option<airk_core::identity::Incarnation>,
    refusal: Value,
) -> Value {
    let Some(instance) = dispatched else {
        return refusal;
    };
    tokio::time::timeout(STARTUP_PROBE, backend.service_startup(instance))
        .await
        .ok()
        .flatten()
        .and_then(|startup| status(scope, "observation", startup))
        .unwrap_or(refusal)
}

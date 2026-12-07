// SPDX-License-Identifier: Apache-2.0
//! Native verification entry points for the built-in gte scorer.

#[cfg(feature = "local-inference")]
use airk_core::workbench_scoring::{GTE_MODEL, GTE_REVISION, GteCatalog, raw_digest};

#[cfg(feature = "local-inference")]
use crate::service_runtime::SCORING_CATALOG as CATALOG;

/// Verify the installed build-bound model and evaluate a frozen reference pair.
#[cfg(feature = "local-inference")]
/// `timing` adds cold-open and warm batch timings at the route's shared
/// four-pair, near-512-token shape, within a longer one-minute deadline.
pub fn verify_runtime(timing: bool) -> anyhow::Result<serde_json::Value> {
    GteCatalog::decode(CATALOG)?;
    let mut report = crate::service_runtime::verify_workbench_runtime(timing)?;
    report["catalog_sha256"] = serde_json::json!(raw_digest(CATALOG));
    report["model"] = serde_json::json!(GTE_MODEL);
    report["revision"] = serde_json::json!(GTE_REVISION);
    Ok(report)
}

/// Diagnostic thread-policy timings for the built-in scorer, each checked
/// against the INT8 witness. Never a gate.
#[cfg(feature = "local-inference")]
pub fn verify_threads(args: &[String]) -> anyhow::Result<serde_json::Value> {
    GteCatalog::decode(CATALOG)?;
    crate::service_runtime::verify_workbench_threads(args)
}

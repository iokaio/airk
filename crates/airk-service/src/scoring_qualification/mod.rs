// SPDX-License-Identifier: Apache-2.0
//! Native verification entry points for the built-in gte scorer.

#[cfg(feature = "local-inference")]
use airk_core::workbench_scoring::{GTE_MODEL, GTE_REVISION, GteCatalog, GteRoute, raw_digest};

#[cfg(feature = "local-inference")]
use crate::service_runtime::SCORING_CATALOG as CATALOG;

/// Verify the embedded classifier and evaluate frozen panel row zero.
/// With timing enabled, also grade all 30 logits and measure one eight-pair request.
#[cfg(feature = "local-inference")]
pub fn verify_runtime(timing: bool) -> anyhow::Result<serde_json::Value> {
    GteCatalog::decode(CATALOG)?;
    let mut report = crate::service_runtime::verify_workbench_runtime(timing)?;
    report["catalog_sha256"] = serde_json::json!(raw_digest(CATALOG));
    report["profile_sha256"] = serde_json::json!(GteRoute::Cpu.digest(raw_digest(CATALOG)));
    report["model"] = serde_json::json!(GTE_MODEL);
    report["revision"] = serde_json::json!(GTE_REVISION);
    Ok(report)
}

/// Measure scoring on the process-wide CPU pool.
#[cfg(feature = "local-inference")]
pub fn verify_threads(args: &[String]) -> anyhow::Result<serde_json::Value> {
    crate::service_runtime::verify_workbench_threads(args)
}

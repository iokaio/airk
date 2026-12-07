// SPDX-License-Identifier: Apache-2.0
//! Build-bound inventory for the built-in gte scorer.

#[cfg(feature = "local-inference")]
use airk_core::workbench_scoring::{GTE_MODEL, GTE_REVISION, GteCatalog, raw_digest};

#[cfg(not(target_os = "macos"))]
pub(crate) const CATALOG: &[u8] =
    include_bytes!("../../../../scripts/workbench-scoring/gte-catalog.json");
/// macOS pins the Core ML placement rewrite in the model_fp16.onnx slot.
#[cfg(target_os = "macos")]
pub(crate) const CATALOG: &[u8] =
    include_bytes!("../../../../scripts/workbench-scoring/gte-catalog-macos.json");

/// Verify the installed build-bound model and evaluate a frozen reference pair.
#[cfg(feature = "local-inference")]
/// `timing` adds cold-open and warm batch timings at the route's shared
/// four-pair, near-512-token shape, within a longer one-minute deadline.
pub fn verify_runtime(gpu: bool, timing: bool) -> anyhow::Result<serde_json::Value> {
    GteCatalog::decode(CATALOG)?;
    let mut report = crate::service_runtime::verify_workbench_runtime(gpu, timing)?;
    report["catalog_sha256"] = serde_json::json!(raw_digest(CATALOG));
    report["model"] = serde_json::json!(GTE_MODEL);
    report["revision"] = serde_json::json!(GTE_REVISION);
    Ok(report)
}

/// Diagnostic GPU route evidence: admission or typed fallback, session load
/// and the frozen pair on GPU and CPU with warm timings. Never a gate.
#[cfg(feature = "local-inference")]
pub fn verify_gpu(args: &[String]) -> anyhow::Result<serde_json::Value> {
    GteCatalog::decode(CATALOG)?;
    let mut report = crate::service_runtime::verify_workbench_gpu(args)?;
    report["catalog_sha256"] = serde_json::json!(raw_digest(CATALOG));
    report["model"] = serde_json::json!(GTE_MODEL);
    Ok(report)
}

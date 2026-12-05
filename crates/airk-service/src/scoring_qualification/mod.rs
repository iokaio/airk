// SPDX-License-Identifier: Apache-2.0
//! Build-bound inventory for the built-in gte scorer.

#[cfg(feature = "local-inference")]
use airk_core::workbench_scoring::{GTE_MODEL, GTE_REVISION, GteCatalog, raw_digest};

pub(crate) const CATALOG: &[u8] =
    include_bytes!("../../../../scripts/workbench-scoring/gte-catalog.json");

/// Verify the installed build-bound model and evaluate a frozen reference pair.
#[cfg(feature = "local-inference")]
pub fn verify_runtime(gpu: bool) -> anyhow::Result<serde_json::Value> {
    GteCatalog::decode(CATALOG)?;
    let mut report = crate::service_runtime::verify_workbench_runtime(gpu)?;
    report["catalog_sha256"] = serde_json::json!(raw_digest(CATALOG));
    report["model"] = serde_json::json!(GTE_MODEL);
    report["revision"] = serde_json::json!(GTE_REVISION);
    Ok(report)
}

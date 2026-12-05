// SPDX-License-Identifier: Apache-2.0
//! Build-bound inventory for the built-in gte scorer.

#[cfg(feature = "local-inference")]
use airk_core::workbench_scoring::{GTE_MODEL, GTE_REVISION, GteCatalog, raw_digest};

pub(crate) const CATALOG: &[u8] =
    include_bytes!("../../../../scripts/workbench-scoring/gte-catalog.json");

/// Return the digest of the signed image's model roster without opening ONNX.
#[cfg(feature = "local-inference")]
pub fn verify_runtime() -> anyhow::Result<serde_json::Value> {
    GteCatalog::decode(CATALOG)?;
    Ok(serde_json::json!({
        "catalog_sha256": raw_digest(CATALOG),
        "model": GTE_MODEL,
        "revision": GTE_REVISION,
        "backend": "cpu"
    }))
}

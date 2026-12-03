// SPDX-License-Identifier: Apache-2.0
//! Catalog and provider probe for the Windows staging candidate.

use airk_core::workbench_scoring::{Backend, Catalog, raw_digest};
use anyhow::{Result, ensure};
use ort::execution_providers::{CUDAExecutionProvider, ExecutionProvider, WebGPUExecutionProvider};

pub(crate) const CATALOG: &[u8] = include_bytes!(env!("AIRK_SCORING_CATALOG_FILE"));

// The static Dawn D3D12 provider links the Windows SDK DirectX GUIDs.
#[link(name = "dxguid")]
unsafe extern "system" {}

/// Inventory the exact embedded catalog and linked ORT providers without
/// creating a model session or admitting an offer.
pub fn verify_runtime() -> Result<serde_json::Value> {
    let catalog = Catalog::decode(CATALOG)?;
    ensure!(
        catalog.profiles.len() == 2
            && catalog
                .profiles
                .iter()
                .any(|p| p.runtime.backend == Backend::Cuda)
            && catalog
                .profiles
                .iter()
                .any(|p| p.runtime.backend == Backend::D3d12),
        "expected the two reviewed Windows scoring profiles"
    );
    ensure!(
        CUDAExecutionProvider::default().is_available()?
            && WebGPUExecutionProvider::default().is_available()?,
        "linked ORT runtime does not contain both Windows scoring providers"
    );
    Ok(serde_json::json!({ "catalog_sha256": raw_digest(CATALOG) }))
}

/// One-shot staging qualification in the exact service executable.
pub fn run_qualification(argv: impl IntoIterator<Item = std::ffi::OsString>) -> Result<()> {
    crate::scoring_qualification::producer::resident::execute(CATALOG, argv)
}

// SPDX-License-Identifier: Apache-2.0
//! Predecessor model metadata for the installed runtime contract.
use anyhow::Result;
fn manifest_bytes() -> Result<Vec<u8>> {
    let profile = airk_retrieval::model_catalog::selected_profile()?;
    Ok(serde_json::to_vec(&profile.manifest)?)
}

pub fn manifest() -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&manifest_bytes()?)?)
}

/// The predecessor rebuild caller still passes its runtime location.
/// The target index is lexical and neither opens nor copies model files.
pub fn bind_service_models(
    kernel: airk_kernel::Kernel,
    _runtime: &std::path::Path,
) -> Result<airk_kernel::Kernel> {
    Ok(kernel)
}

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

/// Tiny compiled metadata is available in the inference-free main executable.
pub fn default_plan() -> Result<airk_core::model_objects::ModelObjectSet> {
    use airk_core::model_objects::{ModelAssetName, ModelObjectRef};
    use anyhow::{Context, ensure};
    use sha2::{Digest, Sha256};
    static PLAN: std::sync::OnceLock<
        std::result::Result<airk_core::model_objects::ModelObjectSet, String>,
    > = std::sync::OnceLock::new();
    PLAN.get_or_init(|| {
        (|| -> Result<_> {
            let bytes = manifest_bytes()?;
            let profile = serde_json::to_value(airk_retrieval::model_catalog::selected_profile()?)?;
            let assets = profile["assets"]
                .as_array()
                .context("model catalog assets missing")?;
            let mut references = std::collections::BTreeMap::new();
            references.insert(
                ModelAssetName::ModelJson,
                ModelObjectRef {
                    sha256: airk_core::identity::Sha256Digest::from_bytes(
                        Sha256::digest(&bytes).into(),
                    ),
                    bytes: bytes.len() as u64,
                },
            );
            for asset in assets {
                let name: ModelAssetName = serde_json::from_value(asset["name"].clone())?;
                ensure!(
                    name != ModelAssetName::ModelJson,
                    "duplicate manifest catalog entry"
                );
                references.insert(
                    name,
                    ModelObjectRef {
                        sha256: asset["sha256"]
                            .as_str()
                            .context("catalog digest missing")?
                            .parse()?,
                        bytes: asset["bytes"].as_u64().context("catalog length missing")?,
                    },
                );
            }
            airk_retrieval::model::plan_from_asset_references(&bytes, references)
        })()
        .map_err(|e| e.to_string())
    })
    .as_ref()
    .cloned()
    .map_err(|_| anyhow::anyhow!("default model metadata is unavailable"))
}

/// The predecessor rebuild caller still passes its runtime location.
/// The target index is lexical and neither opens nor copies model files.
pub fn bind_service_models(
    kernel: airk_kernel::Kernel,
    _runtime: &std::path::Path,
) -> Result<airk_kernel::Kernel> {
    Ok(kernel)
}

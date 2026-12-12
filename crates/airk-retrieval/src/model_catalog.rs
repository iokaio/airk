// SPDX-License-Identifier: Apache-2.0
//! Native feature observations and explicitly qualified automatic model profiles.
//! Inspection is independent of collection state and never opens model assets.
use crate::model::MiniLmManifest;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Serialize)]
pub struct ModelCapabilities {
    pub operating_system: &'static str,
    pub architecture: &'static str,
    pub logical_cpus: usize,
    pub feature_detection: &'static str,
    /// OS-usable CPU instructions, not a claim about selected runtime kernels.
    pub cpu_features: Vec<&'static str>,
    pub runtime: &'static str,
}

pub fn detect_capabilities() -> ModelCapabilities {
    #[allow(unused_mut)]
    let mut features = Vec::new();
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        for (name, available) in [
            ("sse2", std::is_x86_feature_detected!("sse2")),
            ("fma", std::is_x86_feature_detected!("fma")),
            ("avx2", std::is_x86_feature_detected!("avx2")),
            ("avx512f", std::is_x86_feature_detected!("avx512f")),
            ("avx512bw", std::is_x86_feature_detected!("avx512bw")),
            ("avx512vl", std::is_x86_feature_detected!("avx512vl")),
            ("avx512vnni", std::is_x86_feature_detected!("avx512vnni")),
            ("avxvnni", std::is_x86_feature_detected!("avxvnni")),
        ] {
            if available {
                features.push(name);
            }
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        for (name, available) in [
            ("neon", std::arch::is_aarch64_feature_detected!("neon")),
            (
                "dotprod",
                std::arch::is_aarch64_feature_detected!("dotprod"),
            ),
            ("i8mm", std::arch::is_aarch64_feature_detected!("i8mm")),
        ] {
            if available {
                features.push(name);
            }
        }
    }
    features.sort_unstable();
    ModelCapabilities {
        operating_system: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        logical_cpus: std::thread::available_parallelism().map_or(1, usize::from),
        feature_detection: if cfg!(any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "aarch64"
        )) {
            "native_runtime"
        } else {
            "unavailable_for_architecture"
        },
        cpu_features: features,
        runtime: crate::model::minilm_runtime(),
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModelAsset {
    pub name: String,
    pub url: Option<String>,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Qualification {
    pub verified_platforms: Vec<String>,
    pub evidence: String,
    pub scope: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModelProfile {
    pub id: String,
    pub precision: String,
    pub runtime: String,
    pub qualification: Qualification,
    pub manifest: MiniLmManifest,
    pub assets: Vec<ModelAsset>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModelCatalog {
    pub schema: u32,
    pub default_profile: String,
    pub profiles: Vec<ModelProfile>,
}

pub const FP16_PROFILE: &str = "minilm-l6-v2-candle-fp16-v1";

impl ModelCatalog {
    fn validate_fp16(&self) -> Result<()> {
        ensure!(
            self.schema == 3 && self.default_profile == FP16_PROFILE && self.profiles.len() == 1,
            "invalid MiniLM catalog"
        );
        let profile = &self.profiles[0];
        ensure!(
            profile.id == FP16_PROFILE
                && profile.precision == "float16"
                && profile.runtime
                    == format!(
                        "{}/{}",
                        airk_core::embedding::CANDLE_ENGINE_ID,
                        airk_core::embedding::CANDLE_ENGINE_VERSION
                    ),
            "invalid MiniLM profile"
        );
        let manifest = &profile.manifest;
        let pins = [
            (
                "model.fp16.safetensors",
                45_441_912,
                manifest.model_sha256.as_str(),
            ),
            ("config.json", 612, manifest.config_sha256.as_str()),
            (
                "tokenizer.json",
                466_247,
                manifest.tokenizer_sha256.as_str(),
            ),
            ("LICENSE", 11_358, manifest.license_sha256.as_str()),
        ];
        let mut names = BTreeSet::new();
        ensure!(
            profile.assets.len() == pins.len(),
            "unexpected MiniLM asset count"
        );
        for row in &profile.assets {
            ensure!(
                names.insert(&row.name)
                    && row.url.is_none()
                    && pins.contains(&(row.name.as_str(), row.bytes, row.sha256.as_str())),
                "invalid MiniLM asset binding"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod policy_cases;

#[derive(Debug, Serialize)]
pub struct ModelSelection {
    pub profile_id: String,
    pub reason: &'static str,
    pub platform_qualified: bool,
    pub short_input_batch_size: usize,
}

#[derive(Debug, Serialize)]
pub struct ModelCatalogReport {
    pub schema: u32,
    pub capabilities: ModelCapabilities,
    pub catalog: ModelCatalog,
    pub selection: ModelSelection,
}

fn select_profile(catalog: &ModelCatalog, hardware: &ModelCapabilities) -> Result<ModelSelection> {
    catalog.validate_fp16()?;
    ensure!(
        matches!(hardware.architecture, "aarch64" | "x86_64"),
        "unsupported MiniLM architecture"
    );
    let profile = &catalog.profiles[0];
    let platform = format!("{}-{}", hardware.operating_system, hardware.architecture);
    Ok(ModelSelection {
        profile_id: profile.id.clone(),
        reason: "shared_fp16_model",
        platform_qualified: profile.qualification.verified_platforms.contains(&platform),
        // Keep per-text cache keys independent of unrelated inputs on every CPU.
        short_input_batch_size: 1,
    })
}

/// Only these exact pinned exports can execute; arbitrary/FP32 graphs cannot.
pub(crate) fn contains_active_manifest(manifest: &MiniLmManifest) -> Result<bool> {
    let catalog: ModelCatalog = serde_json::from_str(include_str!("model_catalog.json"))?;
    catalog.validate_fp16()?;
    Ok(catalog
        .profiles
        .iter()
        .any(|profile| profile.manifest == *manifest))
}

pub(crate) fn contains_active_asset_references(
    set: &airk_core::model_objects::ModelObjectSet,
) -> Result<bool> {
    use airk_core::model_objects::ModelAssetName;
    set.validate()?;
    let catalog: ModelCatalog = serde_json::from_str(include_str!("model_catalog.json"))?;
    catalog.validate_fp16()?;
    Ok(catalog.profiles.iter().any(|profile| {
        [
            (
                ModelAssetName::ModelFp16Safetensors,
                "model.fp16.safetensors",
            ),
            (ModelAssetName::ConfigJson, "config.json"),
            (ModelAssetName::TokenizerJson, "tokenizer.json"),
            (ModelAssetName::License, "LICENSE"),
        ]
        .into_iter()
        .all(|(name, file)| {
            let Some(reference) = set.assets.get(&name) else {
                return false;
            };
            profile.assets.iter().any(|asset| {
                asset.name == file
                    && reference.sha256.to_string() == asset.sha256
                    && reference.bytes == asset.bytes
            })
        })
    }))
}

pub fn approved_manifest(manifest: &MiniLmManifest) -> Result<()> {
    let catalog: ModelCatalog = serde_json::from_str(include_str!("model_catalog.json"))?;
    catalog.validate_fp16()?;
    ensure!(
        catalog.profiles.iter().any(|p| p.manifest == *manifest),
        "semantic_model_upgrade_required: AIRK requires its bundled MiniLM model"
    );
    Ok(())
}

pub fn selected_profile() -> Result<ModelProfile> {
    let report = inspect_catalog()?;
    report
        .catalog
        .profiles
        .into_iter()
        .find(|p| p.id == report.selection.profile_id)
        .context("selected MiniLM profile missing")
}

pub fn inspect_catalog() -> Result<ModelCatalogReport> {
    let catalog: ModelCatalog = serde_json::from_str(include_str!("model_catalog.json"))
        .context("parse embedded model catalog")?;
    let capabilities = detect_capabilities();
    let selection = select_profile(&catalog, &capabilities)?;
    Ok(ModelCatalogReport {
        schema: 1,
        capabilities,
        catalog,
        selection,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_uses_the_shared_weights_on_each_supported_cpu() -> Result<()> {
        let mut report = inspect_catalog()?;
        for (architecture, features, expected) in [
            ("x86_64", vec![], FP16_PROFILE),
            ("x86_64", vec!["avx2", "avx512f"], FP16_PROFILE),
            ("x86_64", vec!["avxvnni"], FP16_PROFILE),
            ("x86_64", vec!["avx512vnni"], FP16_PROFILE),
            ("aarch64", vec!["neon"], FP16_PROFILE),
        ] {
            report.capabilities.architecture = architecture;
            report.capabilities.cpu_features = features;
            let selection = select_profile(&report.catalog, &report.capabilities)?;
            assert_eq!(selection.profile_id, expected);
            assert_eq!(selection.short_input_batch_size, 1);
        }
        report.capabilities.architecture = "unknown";
        assert!(select_profile(&report.catalog, &report.capabilities).is_err());
        let mut old = report.catalog.profiles[0].manifest.clone();
        old.model_sha256 =
            "6fd5d72fe4589f189f8ebc006442dbb529bb7ce38f8082112682524616046452".into();
        assert!(approved_manifest(&old).is_err());
        Ok(())
    }

    #[test]
    fn catalog_rejects_corrupt_asset_bindings_and_duplicate_paths() -> Result<()> {
        let mut report = inspect_catalog()?;
        report.catalog.profiles[0].assets[0].sha256 = "00".repeat(32);
        assert!(report.catalog.validate_fp16().is_err());
        let mut report = inspect_catalog()?;
        report.catalog.profiles[0].assets[1] = report.catalog.profiles[0].assets[0].clone();
        assert!(report.catalog.validate_fp16().is_err());
        Ok(())
    }
}

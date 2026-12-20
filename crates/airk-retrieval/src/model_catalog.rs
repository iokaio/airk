// SPDX-License-Identifier: Apache-2.0
//! Static predecessor MiniLM metadata for the retained policy witnesses.
//! The witness reads the manifest without opening a collection or model assets.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MiniLmManifest {
    pub schema: u32,
    pub name: String,
    pub license: String,
    pub source: String,
    pub revision: String,
    pub model_sha256: String,
    pub config_sha256: String,
    pub tokenizer_sha256: String,
    pub license_sha256: String,
    pub dimensions: usize,
    pub max_tokens: usize,
    pub pooling: String,
    pub input_ids: String,
    pub attention_mask: String,
    pub token_type_ids: Option<String>,
    pub output: String,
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

fn read_catalog() -> Result<ModelCatalog> {
    let catalog: ModelCatalog = serde_json::from_str(include_str!("model_catalog.json"))
        .context("parse embedded predecessor model catalog")?;
    catalog.validate_fp16()?;
    Ok(catalog)
}

#[cfg(test)]
mod policy_cases;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_rejects_corrupt_asset_bindings_and_duplicate_paths() -> Result<()> {
        let mut catalog = read_catalog()?;
        catalog.profiles[0].assets[0].sha256 = "00".repeat(32);
        assert!(catalog.validate_fp16().is_err());
        let mut catalog = read_catalog()?;
        catalog.profiles[0].assets[1] = catalog.profiles[0].assets[0].clone();
        assert!(catalog.validate_fp16().is_err());
        Ok(())
    }
}

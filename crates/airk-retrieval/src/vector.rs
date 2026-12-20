// SPDX-License-Identifier: Apache-2.0
//! Retained metadata and word-vector fixtures for predecessor provider tests.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

const MAX_DIMENSIONS: usize = 2048;

/// A deliberately provisioned local word-vector model. No network or hashed fallback.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelManifest {
    pub schema: u32,
    pub name: String,
    pub license: String,
    pub sha256: String,
    pub dimensions: usize,
}

pub struct LocalModel {
    pub manifest: ModelManifest,
    vocabulary: BTreeMap<String, Vec<f32>>,
}

impl LocalModel {
    /// `model.json` declares the digest of `vocabulary.json` in this directory.
    /// Vocabulary is a JSON map of lowercase tokens to finite pretrained vectors.
    pub fn open(directory: &Path) -> Result<Self> {
        Self::open_assets(&crate::model::DirectoryAssets(directory))
    }
    pub(crate) fn open_assets(
        source: &dyn airk_core::model_objects::ModelAssetSource,
    ) -> Result<Self> {
        use airk_core::model_objects::ModelAssetName;
        let manifest: ModelManifest =
            serde_json::from_slice(&source.read_asset(ModelAssetName::ModelJson, 16_384)?)
                .context("local embeddings not ready: missing/invalid model manifest")?;
        ensure!(
            manifest.schema == 1 && (1..=MAX_DIMENSIONS).contains(&manifest.dimensions),
            "unsupported local embedding specification"
        );
        ensure!(
            !manifest.name.trim().is_empty() && !manifest.license.trim().is_empty(),
            "model name and license required"
        );
        let bytes = source.read_asset(ModelAssetName::VocabularyJson, 268_435_456)?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == manifest.sha256,
            "local model digest mismatch"
        );
        let vocabulary: BTreeMap<String, Vec<f32>> = serde_json::from_slice(&bytes)?;
        ensure!(
            !vocabulary.is_empty() && vocabulary.len() <= 1_000_000,
            "model vocabulary size invalid"
        );
        for (word, vector) in &vocabulary {
            ensure!(
                !word.is_empty() && word.len() <= 1024 && *word == word.to_lowercase(),
                "invalid model token"
            );
            validate_vector(vector, manifest.dimensions)?;
        }
        Ok(Self {
            manifest,
            vocabulary,
        })
    }

    /// Mean word vectors followed by L2 normalization; unknown words are skipped.
    /// None means there was no model evidence, never a fabricated fallback vector.
    pub fn embed_text(&self, text: &str) -> Result<Option<Vec<f32>>> {
        let mut sum = vec![0.0f64; self.manifest.dimensions];
        let mut count = 0u64;
        for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
            if let Some(vector) = self.vocabulary.get(&word.to_lowercase()) {
                for (value, component) in sum.iter_mut().zip(vector) {
                    *value += f64::from(*component);
                }
                count += 1;
            }
        }
        if count == 0 {
            return Ok(None);
        }
        let norm = sum.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm == 0.0 {
            return Ok(None);
        }
        let vector: Vec<f32> = sum.into_iter().map(|v| (v / norm) as f32).collect();
        validate_vector(&vector, self.manifest.dimensions)?;
        Ok(Some(vector))
    }
}

impl airk_core::EmbeddingProvider for LocalModel {
    fn specification(&self) -> &str {
        &self.manifest.sha256
    }
    fn embed(&self, text: &[String]) -> Result<Vec<Vec<f32>>> {
        text.iter()
            .map(|text| {
                self.embed_text(text)?
                    .context("local embedding not ready: no recognized model tokens")
            })
            .collect()
    }
}

fn validate_vector(vector: &[f32], dimensions: usize) -> Result<()> {
    ensure!(
        vector.len() == dimensions && vector.iter().all(|x| x.is_finite() && x.abs() <= 1.0e10),
        "invalid embedding dimensions or components"
    );
    Ok(())
}

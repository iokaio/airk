// SPDX-License-Identifier: Apache-2.0
//! Built-in gte payload and route limits shared by the service and retrieval.

use crate::identity::{Sha256Digest, framed_digest};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::collections::BTreeSet;

pub const GTE_CATALOG_SCHEMA: &str = "airk.workbench.gte-catalog/2";
pub const GTE_MODEL: &str = "Alibaba-NLP/gte-reranker-modernbert-base";
pub const GTE_REVISION: &str = "f7481e6055501a30fb19d090657df9ec1f79ab2c";
pub const GTE_WEIGHTS: &str = "model.fp16.safetensors";
pub const GTE_CONFIG: &str = "config.json";
pub const GTE_TOKENIZER: &str = "tokenizer.json";
pub const GTE_MAX_QUERY_BYTES: usize = 16_384;
/// A passage longer than this is cut at a character boundary before it is
/// tokenized, and the result discloses the shortened span (decision 86).
pub const GTE_MAX_PASSAGE_BYTES: usize = 8192;
/// A query keeps its first 256 tokens for scoring, so every passage keeps at
/// least 253 of the 512 compiled positions (decision 86).
pub const GTE_MAX_QUERY_TOKENS: usize = 256;
/// Maximum wait to acquire the single scorer lane.
pub const GTE_LANE_WAIT_MS: u64 = 2000;
pub const GTE_COLD_MS: u64 = 10_000;
/// Peak service reservation for the first resident CPU scorer lane.
pub const GTE_FIRST_LANE_BYTES: u64 = 1280 << 20;
/// Additional service reservation for a second scorer lane.
pub const GTE_EXTRA_LANE_BYTES: u64 = 256 << 20;
/// CPU threshold for considering a second lane under Balanced or Throughput.
pub const GTE_SECOND_LANE_MIN_CPUS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GteRoute {
    Cpu,
}

impl GteRoute {
    /// The most candidates one request may offer for scoring.
    pub const MAX_PAIRS: usize = GteRoute::Cpu.max_pairs();

    pub const fn max_pairs(self) -> usize {
        match self {
            Self::Cpu => 10,
        }
    }

    pub const fn max_pair_tokens(self) -> usize {
        512
    }

    pub fn digest(self, catalog: Sha256Digest) -> Sha256Digest {
        framed_digest(
            b"airk.workbench.gte-route/2",
            &[
                catalog.as_bytes(),
                b"candle-cpu",
                b"0.11.1",
                GTE_WEIGHTS.as_bytes(),
            ],
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GteFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: Sha256Digest,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GteCatalog {
    schema: String,
    model: String,
    revision: String,
    pub files: Vec<GteFile>,
}

impl GteCatalog {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 4096, "gte catalog exceeds its byte bound");
        let catalog: Self = serde_json::from_slice(bytes)?;
        ensure!(
            catalog.schema == GTE_CATALOG_SCHEMA
                && catalog.model == GTE_MODEL
                && catalog.revision == GTE_REVISION,
            "gte catalog identity differs"
        );
        let required: BTreeSet<_> = [
            GTE_WEIGHTS,
            GTE_TOKENIZER,
            GTE_CONFIG,
            "LICENSE-Apache-2.0.txt",
            "NOTICE.md",
        ]
        .into_iter()
        .collect();
        ensure!(
            catalog.files.len() == required.len()
                && catalog
                    .files
                    .iter()
                    .map(|file| file.path.as_str())
                    .collect::<BTreeSet<_>>()
                    == required
                && catalog.files.iter().all(|file| {
                    (1..=512 << 20).contains(&file.bytes)
                        && file.sha256.as_bytes().iter().any(|&byte| byte != 0)
                }),
            "gte catalog file roster differs"
        );
        Ok(catalog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gte_cpu_profile_binds_catalog_engine_version_and_weight_name() -> Result<()> {
        let fixture: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/split/i3/cpu-scoring.json"
        ))?;
        let catalog = serde_json::from_value(fixture["status"]["catalog_sha256"].clone())?;
        assert_eq!(
            GteRoute::Cpu.digest(catalog).to_string(),
            fixture["cpu_profile_sha256"]
        );
        Ok(())
    }
}

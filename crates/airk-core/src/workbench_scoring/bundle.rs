// SPDX-License-Identifier: Apache-2.0
//! Built-in gte payload and route limits shared by the service and retrieval.

use super::{Backend, Vendor};
use crate::identity::{Sha256Digest, framed_digest};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::collections::BTreeSet;

pub const GTE_CATALOG_SCHEMA: &str = "airk.workbench.gte-catalog/1";
pub const GTE_MODEL: &str = "Alibaba-NLP/gte-reranker-modernbert-base";
pub const GTE_REVISION: &str = "f7481e6055501a30fb19d090657df9ec1f79ab2c";
pub const GTE_INSTALL_DIR: &str = "models/workbench-scoring/gte-reranker-modernbert-base";
pub const GTE_TOKENIZER: &str = "tokenizer.json";
pub const GTE_MAX_QUERY_BYTES: usize = 16_384;
pub const GTE_MAX_PASSAGE_BYTES: usize = 8192;
pub const GTE_WARM_MS: u64 = 2000;
pub const GTE_COLD_MS: u64 = 10_000;
/// Background budget for one GPU route admission and warm-up. Requests never
/// wait for it; they keep the warm and cold budgets above and use CPU until the
/// GPU session is resident (decision 76 coordinator contract, 6 December 2026).
pub const GTE_GPU_COLD_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GteRoute {
    Cpu,
    Cuda,
    /// ONNX Runtime's Core ML provider on Apple silicon (decision 83).
    CoreMl,
}

impl GteRoute {
    pub const MAX_PAIRS: usize = GteRoute::Cuda.max_pairs();

    pub const fn backend(self) -> Backend {
        match self {
            Self::Cpu => Backend::Cpu,
            Self::Cuda => Backend::Cuda,
            Self::CoreMl => Backend::Metal,
        }
    }

    pub const fn vendor(self) -> Vendor {
        match self {
            Self::Cpu => Vendor::Other,
            Self::Cuda => Vendor::Nvidia,
            Self::CoreMl => Vendor::Apple,
        }
    }

    pub const fn is_gpu(self) -> bool {
        !matches!(self, Self::Cpu)
    }

    pub const fn graph(self) -> &'static str {
        match self {
            Self::Cpu => "model_int8.onnx",
            Self::Cuda | Self::CoreMl => "model_fp16.onnx",
        }
    }

    /// Core ML keeps the CPU pair bound: its measured peak at four 512-token
    /// pairs was 2.1 GB of unified memory on the 8 GB Mac Neo.
    pub const fn max_pairs(self) -> usize {
        match self {
            Self::Cpu | Self::CoreMl => 4,
            Self::Cuda => 8,
        }
    }

    pub const fn max_pair_tokens(self) -> usize {
        512
    }

    pub const fn max_total_tokens(self) -> usize {
        self.max_pairs() * self.max_pair_tokens()
    }

    pub fn digest(self, catalog: Sha256Digest) -> Sha256Digest {
        framed_digest(
            b"airk.workbench.gte-route/1",
            &[catalog.as_bytes(), self.graph().as_bytes()],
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
    install_relative_dir: String,
    pub files: Vec<GteFile>,
}

impl GteCatalog {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 4096, "gte catalog exceeds its byte bound");
        let catalog: Self = serde_json::from_slice(bytes)?;
        ensure!(
            catalog.schema == GTE_CATALOG_SCHEMA
                && catalog.model == GTE_MODEL
                && catalog.revision == GTE_REVISION
                && catalog.install_relative_dir == GTE_INSTALL_DIR,
            "gte catalog identity differs"
        );
        let required: BTreeSet<_> = [
            GteRoute::Cpu.graph(),
            GteRoute::Cuda.graph(),
            GTE_TOKENIZER,
            "config.json",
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

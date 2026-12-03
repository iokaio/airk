// SPDX-License-Identifier: Apache-2.0
//! Unsigned development exercise. The staging entry cannot call this module.

use super::{
    scorer::{self, AssetSet},
    smoke, write_receipt,
};
use airk_core::{
    arbiter::{Asset, AssetRole},
    identity::Sha256Digest,
    workbench_scoring::{AdapterFit, Backend, Limits, Vendor, raw_digest},
};
use airk_process::directory::OpenedDirectory;
use airk_retrieval::arbiter::compiler::{Candidate, focus::workbench_compiler_profile};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct ExportReceipt {
    outputs: Vec<ExportFile>,
}

#[derive(Deserialize)]
struct ExportFile {
    file: String,
    bytes: u64,
    sha256: Sha256Digest,
}

fn development_assets(path: &Path, sha256: &str) -> Result<AssetSet> {
    let receipt = fs::read(path.join("export-receipt.json"))?;
    ensure!(
        raw_digest(&receipt) == sha256.parse()?,
        "development export receipt has another identity"
    );
    let receipt: ExportReceipt = serde_json::from_slice(&receipt)?;
    let roster: Vec<_> = receipt
        .outputs
        .into_iter()
        .map(|output| Asset {
            role: match output.file.as_str() {
                "model.onnx" => AssetRole::Model,
                "tokenizer.json" => AssetRole::Tokenizer,
                "LICENSE" => AssetRole::Notice,
                _ => AssetRole::ExternalWeights,
            },
            name: output.file,
            bytes: output.bytes,
            sha256: output.sha256,
        })
        .collect();
    let tokenizer = fs::read(path.join("tokenizer.json"))?;
    let descriptor = workbench_compiler_profile(&tokenizer)?;
    AssetSet::admit(path, &roster, Some(&descriptor))
}

#[test]
#[ignore = "explicit unsigned dual-provider development run with retained authenticated Qwen exports"]
fn measure_dual_provider_qwen_in_resident_test_image() -> Result<()> {
    let dir = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .context("missing development fixture directory")
    };
    let only = match std::env::var("AIRK_WB_DEVELOPMENT_ARM").as_deref() {
        Err(std::env::VarError::NotPresent) => None,
        Ok("cuda") => Some(Backend::Cuda),
        Ok("d3d12") => Some(Backend::D3d12),
        _ => anyhow::bail!("invalid development scoring arm"),
    };
    let cases_per_batch = match std::env::var("AIRK_WB_DEVELOPMENT_MODE").as_deref() {
        Err(std::env::VarError::NotPresent) => 8,
        Ok("smoke") => 2,
        _ => anyhow::bail!("invalid development scoring workload"),
    };
    let scratch = dir("AIRK_WB_DUAL_SCRATCH")?;
    let receipt = OpenedDirectory::open(&scratch)?;
    let fit = AdapterFit {
        class: "rtx-a6000-development".into(),
        vendor: Vendor::Nvidia,
        device_id: "10de-2230-145910de-a1".into(),
        driver: "32.0.15.9706".into(),
        unified: false,
    };
    for (backend, variable, sha256, name) in [
        (
            Backend::Cuda,
            "AIRK_WB_DUAL_EXPORT_CUDA",
            "4efc01182eb9502534eca20a6c41bb101f78d85e9692a85fbe281565d65845c4",
            "development-cuda.json",
        ),
        // This override only exists in this test build.
        (
            Backend::D3d12,
            "AIRK_WB_DUAL_EXPORT_D3D12",
            "ba57590badbbade9508631b40ef4810b6707fd7218517a193650dcae8fd3ebfb",
            "development-d3d12.json",
        ),
    ] {
        if only.is_some_and(|selected| selected != backend) {
            continue;
        }
        let cuda = backend == Backend::Cuda;
        let limits = Limits {
            max_candidates: cases_per_batch,
            max_pair_tokens: 1024,
            max_total_tokens: 1024 * u16::from(cases_per_batch),
            warm_ms: 2000,
            cold_ms: 10000,
            min_free_device_bytes: if cuda { 16 } else { 8 } << 30,
            min_free_host_bytes: if cuda { 8 } else { 6 } << 30,
            max_peak_device_bytes: if cuda { 12 } else { 5 } << 30,
            max_peak_host_bytes: if cuda { 6 } else { 4 } << 30,
            peak_disk_bytes: 16 << 30,
        };
        let assets = development_assets(&dir(variable)?, sha256)?;
        let (fixture, cases) = smoke::prepare(&assets, &limits)?;
        let first = fixture
            .first()
            .context("frozen development smoke fixture empty")?;
        let maximum: Vec<_> = (0..cases_per_batch)
            .map(|index| Candidate {
                id: format!("max-{index}"),
                text: if index % 2 == 0 {
                    first.relevant.clone()
                } else {
                    first.control.clone()
                },
            })
            .collect();
        let maximum = assets.compile(&first.question, &maximum, &limits)?;
        let selection = if cuda {
            scorer::Selection::CompareCudaChunks
        } else {
            scorer::Selection::ForceD3d12OnA6000
        };
        let observed = scorer::run(
            selection, &fit, &limits, &assets, &cases, &maximum, &scratch,
        )?;
        write_receipt(
            &receipt,
            name,
            &serde_json::json!({
                "schema":"airk.private-workbench-dual-development/1",
                "release_qualification":false,
                "maximum_profile_batch":cases_per_batch == 8,
                "backend":backend,"forced_development":!cuda,
                "adapter":fit,"logits":observed.logits,
                "chunk_parity":observed.chunk_parity,
                "cuda_host_admission":cuda.then(|| serde_json::json!({
                    "required_peak_bytes":limits.max_peak_host_bytes,
                    "safety_margin_bytes":airk_core::workbench_scoring::HOST_MEMORY_SAFETY_MARGIN,
                })),
                "tensors":observed.tensors,"prompts":observed.prompts,
                "limits":limits,
                "resources":observed.resources,
                "within_fit_caps": {
                    "cold":observed.resources.cold_p95_ms <= limits.cold_ms,
                    "warm":observed.resources.warm_p95_ms <= limits.warm_ms,
                    "dedicated":observed.resources.peak_device_bytes <= limits.max_peak_device_bytes,
                    "host":observed.resources.peak_host_bytes <= limits.max_peak_host_bytes,
                    "disk":observed.resources.peak_disk_bytes <= limits.peak_disk_bytes,
                },
            }),
        )?;
        smoke::observe(&observed.tensors, &observed.logits, fixture.len())?;
    }
    Ok(())
}

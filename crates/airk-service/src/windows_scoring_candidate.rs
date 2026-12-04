// SPDX-License-Identifier: Apache-2.0
//! Catalog and provider probe for the Windows staging candidate.

use airk_core::workbench_scoring::{Backend, Catalog, Profile, raw_digest};
use anyhow::{Result, ensure};
use ort::execution_providers::{
    CPUExecutionProvider, CUDAExecutionProvider, ExecutionProvider, WebGPUExecutionProvider,
};

const CATALOG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/scoring-manifest.json"));

fn compiled_catalog() -> Result<Catalog> {
    use airk_core::workbench_scoring::FilePin;
    let manifest = FilePin {
        bytes: env!("AIRK_SCORING_MANIFEST_BYTES").parse()?,
        sha256: env!("AIRK_SCORING_MANIFEST_SHA256").parse()?,
    };
    Catalog::decode_pinned(CATALOG, &manifest)
}

// The static Dawn D3D12 provider links the Windows SDK DirectX GUIDs.
#[link(name = "dxguid")]
unsafe extern "system" {}

/// Inventory the exact embedded catalog and linked ORT providers without
/// creating a model session or admitting an offer.
pub fn verify_runtime() -> Result<serde_json::Value> {
    let catalog = compiled_catalog()?;
    ensure!(
        (2..=3).contains(&catalog.profiles.len())
            && catalog
                .profiles
                .iter()
                .any(|p| p.runtime.backend == Backend::Cuda)
            && catalog
                .profiles
                .iter()
                .any(|p| p.runtime.backend == Backend::D3d12),
        "expected CUDA and WebGPU, with an optional CPU scoring profile"
    );
    ensure!(
        CUDAExecutionProvider::default().is_available()?
            && WebGPUExecutionProvider::default().is_available()?,
        "linked ORT runtime does not contain both Windows scoring providers"
    );
    Ok(serde_json::json!({ "catalog_sha256": raw_digest(CATALOG) }))
}

pub(crate) fn available_profiles() -> Result<Vec<Profile>> {
    use crate::scoring_qualification::producer::resident::memory::Adapter;

    let mut profiles = Vec::new();
    for profile in catalog_for_offers()?.profiles {
        let linked = match profile.runtime.backend {
            Backend::Cpu => CPUExecutionProvider::default().is_available()?,
            Backend::Cuda => CUDAExecutionProvider::default().is_available()?,
            Backend::D3d12 => WebGPUExecutionProvider::default().is_available()?,
            _ => false,
        };
        if linked && Adapter::open(&profile.fit).is_ok() {
            profiles.push(profile);
        }
    }
    Ok(profiles)
}

pub(crate) fn admitted_profile(
    digest: airk_core::identity::Sha256Digest,
) -> Result<Option<Profile>> {
    let catalog = catalog_for_offers()?;
    Ok(catalog
        .profiles
        .into_iter()
        .find(|profile| profile.digest().ok() == Some(digest)))
}

fn catalog_for_offers() -> Result<Catalog> {
    crate::scoring_qualification::producer::resident::catalog_for_offers(compiled_catalog()?)
}

/// One-shot staging qualification in the exact service executable.
pub fn run_qualification(argv: impl IntoIterator<Item = std::ffi::OsString>) -> Result<()> {
    crate::scoring_qualification::producer::resident::execute(CATALOG, argv)
}

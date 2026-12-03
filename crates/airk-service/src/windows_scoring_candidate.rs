// SPDX-License-Identifier: Apache-2.0
//! Catalog and provider probe for the Windows staging candidate.

use airk_core::workbench_scoring::{
    Availability, Backend, Catalog, Disposition, Profile, raw_digest,
};
use anyhow::{Result, ensure};
use ort::execution_providers::{
    CPUExecutionProvider, CUDAExecutionProvider, ExecutionProvider, WebGPUExecutionProvider,
};

pub(crate) const CATALOG: &[u8] = include_bytes!(env!("AIRK_SCORING_CATALOG_FILE"));

// The static Dawn D3D12 provider links the Windows SDK DirectX GUIDs.
#[link(name = "dxguid")]
unsafe extern "system" {}

/// Inventory the exact embedded catalog and linked ORT providers without
/// creating a model session or admitting an offer.
pub fn verify_runtime() -> Result<serde_json::Value> {
    let catalog = Catalog::decode(CATALOG)?;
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

pub(crate) fn available_profiles() -> Result<Vec<(Profile, Availability)>> {
    use crate::scoring_qualification::{VerifiedQualification, verify_current_windows};
    use std::sync::OnceLock;

    static QUALIFICATION: OnceLock<Option<VerifiedQualification>> = OnceLock::new();
    use crate::scoring_qualification::producer::resident::{catalog_for_offers, memory::Adapter};

    let verified = QUALIFICATION.get_or_init(|| verify_current_windows(CATALOG).ok());
    let mut profiles = Vec::new();
    for profile in catalog_for_offers(CATALOG)?.profiles {
        let linked = match profile.runtime.backend {
            Backend::Cpu => CPUExecutionProvider::default().is_available()?,
            Backend::Cuda => CUDAExecutionProvider::default().is_available()?,
            Backend::D3d12 => WebGPUExecutionProvider::default().is_available()?,
            _ => false,
        };
        if linked && Adapter::open(&profile.fit).is_ok() {
            let qualification = verified.as_ref().and_then(|proof| {
                let offered = proof.offer_for(&profile.fit).ok()??;
                let digest = profile.digest().ok()?;
                if offered != &profile {
                    return None;
                }
                proof
                    .proof()
                    .ok()?
                    .rows
                    .iter()
                    .find(|row| row.profile_sha256 == digest)
                    .map(|row| row.disposition)
            });
            let availability = match qualification {
                Some(Disposition::Qualified) => Availability::Qualified,
                Some(Disposition::QualifiedWithNotedGap) => Availability::QualifiedWithNotedGap,
                None => Availability::Unverified,
            };
            profiles.push((profile, availability));
        }
    }
    Ok(profiles)
}

pub(crate) fn admitted_profile(
    digest: airk_core::identity::Sha256Digest,
) -> Result<Option<Profile>> {
    let catalog = crate::scoring_qualification::producer::resident::catalog_for_offers(CATALOG)?;
    Ok(catalog
        .profiles
        .into_iter()
        .find(|profile| profile.digest().ok() == Some(digest)))
}

/// One-shot staging qualification in the exact service executable.
pub fn run_qualification(argv: impl IntoIterator<Item = std::ffi::OsString>) -> Result<()> {
    crate::scoring_qualification::producer::resident::execute(CATALOG, argv)
}

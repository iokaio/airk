// SPDX-License-Identifier: Apache-2.0

//! Offline authentication for the exact runtime package and resident image.

mod bundle;
mod image;
pub mod producer;

use airk_core::workbench_scoring::{
    AdapterFit, Catalog, PackageBinding, Profile, Qualification, Target, validate_qualification,
};
use airk_process::directory::OpenedDirectory;
use anyhow::{Result, ensure};
use image::HeldFile;
use std::path::{Path, PathBuf};

const PROOF: &str = "proofs/scoring-qualification.json";
const BUNDLE: &str = "proofs/scoring-qualification.sigstore.json";

/// Package paths and identities derived from the native install inventory and
/// the release and catalog bound to the trusted native image.
pub struct Package<'a> {
    pub runtime: &'a Path,
    pub service: &'a Path,
    pub client: &'a Path,
    pub catalog: &'a [u8],
    pub binding: &'a PackageBinding,
}

/// Holds the exact verified files and path custody for the current admission.
pub struct VerifiedQualification {
    root_path: PathBuf,
    root: OpenedDirectory,
    files: [(PathBuf, HeldFile); 4],
    proof: Qualification,
    catalog: Catalog,
    running: bool,
}

impl VerifiedQualification {
    /// Recheck the rooted names and held file identities before consuming
    /// evidence, keeping the handles alive across the caller's decision.
    pub fn recheck(&self) -> Result<()> {
        let root = OpenedDirectory::open(&self.root_path)?;
        ensure!(
            root.identity()? == self.root.identity()?,
            "qualification runtime root changed"
        );
        for (index, (path, file)) in self.files.iter().enumerate() {
            file.recheck(&root, path, index < 2)?;
        }
        Ok(())
    }

    pub fn proof(&self) -> Result<&Qualification> {
        self.recheck()?;
        Ok(&self.proof)
    }

    /// Resolve an offer from this authenticated catalog using an exact live
    /// adapter and driver observation. Vendor-only probing grants no offer.
    pub fn offer_for(&self, observed: &AdapterFit) -> Result<Option<&Profile>> {
        self.recheck()?;
        ensure!(
            self.running,
            "an installed running image is required for a scoring offer"
        );
        let target = self.proof.binding.target;
        Ok(self.catalog.profiles.iter().find(|profile| {
            profile.fit == *observed && profile.runtime.backend == observed.backend(target)
        }))
    }
}

/// Verification for native setup. The service image is part of the staged pair.
pub fn verify_staged(package: Package<'_>) -> Result<VerifiedQualification> {
    verify(package, false, bundle::authenticate)
}

/// Verification for the resident service. The held service image must be the
/// one mapped into this process in addition to matching the signed proof.
pub fn verify_installed(package: Package<'_>) -> Result<VerifiedQualification> {
    verify(package, true, bundle::authenticate)
}

fn verify(
    package: Package<'_>,
    running: bool,
    authenticate: impl FnOnce(&[u8], &[u8], &PackageBinding) -> Result<()>,
) -> Result<VerifiedQualification> {
    ensure!(
        Some(package.binding.target) == Target::HOST,
        "qualification target differs from this host"
    );
    let root = OpenedDirectory::open(package.runtime)?;
    let proof_path = Path::new(PROOF);
    let bundle_path = Path::new(BUNDLE);
    let mut proof = HeldFile::open(&root, proof_path, false)?;
    let mut bundle = HeldFile::open(&root, bundle_path, false)?;
    let proof_bytes = proof.bytes(bundle::MAX_PROOF_BYTES)?;
    let bundle_bytes = bundle.bytes(bundle::MAX_PROOF_BYTES)?;
    authenticate(&proof_bytes, &bundle_bytes, package.binding)?;
    let qualification = Qualification::decode(&proof_bytes)?;
    ensure!(
        serde_json::to_vec(&qualification)? == proof_bytes,
        "scoring qualification is not the canonical native form"
    );
    validate_qualification(package.catalog, package.binding, Some(&qualification))?;

    let mut service = HeldFile::open(&root, package.service, true)?;
    let mut client = HeldFile::open(&root, package.client, true)?;
    service.authenticate(&package.binding.service, running)?;
    client.authenticate(&package.binding.client, false)?;
    let verified = VerifiedQualification {
        root_path: package.runtime.to_owned(),
        root,
        files: [
            (package.service.to_owned(), service),
            (package.client.to_owned(), client),
            (proof_path.to_owned(), proof),
            (bundle_path.to_owned(), bundle),
        ],
        proof: qualification,
        catalog: Catalog::decode(package.catalog)?,
        running,
    };
    verified.recheck()?;
    Ok(verified)
}

#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
pub(crate) fn verify_current_windows(catalog: &[u8]) -> Result<VerifiedQualification> {
    use airk_core::{runtime_metadata::SplitRuntimeMetadata, workbench_scoring::raw_digest};
    use anyhow::Context;

    let image = std::env::current_exe()?;
    let runtime = image.parent().context("resident runtime package path")?;
    let root = OpenedDirectory::open(runtime)?;
    let metadata_bytes =
        HeldFile::open(&root, Path::new("airk-runtime.json"), false)?.bytes(65_536)?;
    let metadata = SplitRuntimeMetadata::decode(&metadata_bytes)?;
    metadata.validate_target(env!("CARGO_PKG_VERSION"), "windows", "x86_64")?;
    let service = Path::new(metadata.service_relative_path()?);
    let client = Path::new(metadata.cli_relative_path()?);

    // Before signature verification only use the proof to discover its
    // proposed invocation. The trusted bundle checks issuer, workflow and
    // invocation, and exact held image hashes and the embedded catalog are
    // independently checked by verify_installed.
    let proof = HeldFile::open(&root, Path::new(PROOF), false)?.bytes(bundle::MAX_PROOF_BYTES)?;
    let proposed = Qualification::decode(&proof)?.binding;
    let build_bytes = HeldFile::open(&root, Path::new("airk-build.json"), false)?.bytes(65_536)?;
    ensure!(
        proposed.release_tag == concat!("v", env!("CARGO_PKG_VERSION"))
            && proposed.catalog_sha256 == raw_digest(catalog)
            && proposed.build_sha256 == raw_digest(&build_bytes)
            && proposed.service.sha256 == metadata.airk_sha256
            && proposed.client.sha256 == metadata.airkctl_sha256,
        "qualification does not match the installed release metadata"
    );
    verify_installed(Package {
        runtime,
        service,
        client,
        catalog,
        binding: &proposed,
    })
}

#[cfg(test)]
mod tests;

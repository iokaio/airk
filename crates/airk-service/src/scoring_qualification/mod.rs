// SPDX-License-Identifier: Apache-2.0

//! Offline authentication for the exact runtime package and resident image.

mod bundle;
mod image;

use airk_core::workbench_scoring::{PackageBinding, Qualification, Target, validate_qualification};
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
}

/// Verification for native setup. The service image is part of the staged pair.
pub fn verify_staged(package: Package<'_>) -> Result<VerifiedQualification> {
    verify(package, false)
}

/// Verification for the resident service. The held service image must be the
/// one mapped into this process in addition to matching the signed proof.
pub fn verify_installed(package: Package<'_>) -> Result<VerifiedQualification> {
    verify(package, true)
}

fn verify(package: Package<'_>, running: bool) -> Result<VerifiedQualification> {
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
    bundle::authenticate(&proof_bytes, &bundle_bytes, package.binding)?;
    let qualification = Qualification::decode(&proof_bytes)?;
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
    };
    verified.recheck()?;
    Ok(verified)
}

#[cfg(test)]
mod tests;

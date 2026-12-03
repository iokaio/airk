// SPDX-License-Identifier: Apache-2.0
//! Build-only producer for independently admitted Windows qualification evidence.

mod artifacts;
mod evidence;
#[cfg(any(
    test,
    all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows")
))]
mod quality;
#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
pub(crate) mod resident;

use super::image::HeldFile;
use airk_core::{
    identity::Sha256Digest,
    workbench_scoring::{
        Catalog, ComparisonPolicy, FilePin, NamedPin, PackageBinding, QUALIFICATION_SCHEMA,
        Qualification, QualificationRow, Target, raw_digest, validate_qualification,
    },
};
use airk_process::directory::OpenedDirectory;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

const ADMISSION_SCHEMA: &str = "airk.workbench.scoring-admission/1";
const ADMISSION: &str = "admission.json";
const SIGNING: &str = "signing.json";
const BUILD: &str = "runtime/airk-build.json";
const INSTALL: &str = "runtime/airk-install.json";
const CATALOG: &str = "catalog.json";
const EVIDENCE: &str = "windows-evidence.json";
const CUDA: &str = "export-cuda.json";
const WEBGPU: &str = "export-d3d12.json";
const CPU: &str = "export-cpu.json";
const RELEASE_LOCK: &str = "release-lock.json";
const RELEASE_LOCK_SCHEMA: &str = "airk.workbench.scoring-release-lock/1";
const MAX_RECEIPT_BYTES: u64 = 2 * 1024 * 1024;

pub struct Invocation {
    pub source_commit: String,
    pub source_tree: String,
    pub run_id: u64,
    pub run_attempt: u32,
}

pub struct IndependentPins {
    pub signing: Sha256Digest,
    pub build: Sha256Digest,
    pub catalog: Sha256Digest,
    pub release_lock: Sha256Digest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseLock {
    schema: String,
    release_qualification: bool,
    target: Target,
    release_tag: String,
    source_commit: String,
    source_tree: String,
    catalog_sha256: Sha256Digest,
    source_inputs_sha256: Sha256Digest,
    static_ort_lock_sha256: Sha256Digest,
    static_ort_receipt_sha256: Sha256Digest,
    export_cuda: FilePin,
    export_d3d12: FilePin,
    #[serde(default)]
    export_cpu: Option<FilePin>,
    frozen_suite: FilePin,
    publisher_fp16_reference: FilePin,
    review: FilePin,
    frozen_tolerances: FilePin,
    comparison_policy: ComparisonPolicy,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Admission {
    schema: String,
    release_tag: String,
    source_commit: String,
    source_tree: String,
    target: Target,
    files: BTreeMap<String, FilePin>,
}

impl ReleaseLock {
    fn export(
        &self,
        backend: airk_core::workbench_scoring::Backend,
    ) -> Result<(&'static str, &FilePin)> {
        use airk_core::workbench_scoring::Backend;
        match backend {
            Backend::Cuda => Ok((CUDA, &self.export_cuda)),
            Backend::D3d12 => Ok((WEBGPU, &self.export_d3d12)),
            Backend::Cpu => Ok((
                CPU,
                self.export_cpu
                    .as_ref()
                    .context("reviewed CPU export is absent")?,
            )),
            _ => anyhow::bail!("provider has no Windows release export"),
        }
    }
    fn validate(&self, invocation: &Invocation, catalog: Sha256Digest) -> Result<()> {
        ensure!(
            self.schema == RELEASE_LOCK_SCHEMA
                && self.release_qualification
                && self.target == Target::WindowsX64
                && self.release_tag == concat!("v", env!("CARGO_PKG_VERSION"))
                && self.source_commit == invocation.source_commit
                && self.source_tree == invocation.source_tree
                && self.catalog_sha256 == catalog
                && invocation.run_id > 0
                && invocation.run_attempt > 0,
            "invalid or stale scoring release lock"
        );
        Ok(())
    }
}

fn read(root: &OpenedDirectory, path: &str) -> Result<Vec<u8>> {
    let path = Path::new(path);
    let mut file = HeldFile::open(root, path, false)?;
    let bytes = file.bytes(MAX_RECEIPT_BYTES)?;
    file.recheck(root, path, false)?;
    Ok(bytes)
}

fn pin(bytes: &[u8]) -> FilePin {
    FilePin {
        bytes: bytes.len() as u64,
        sha256: raw_digest(bytes),
    }
}

impl Admission {
    fn read(&self, root: &OpenedDirectory, path: &str) -> Result<Vec<u8>> {
        let bytes = read(root, path)?;
        ensure!(
            self.files.get(path) == Some(&pin(&bytes)),
            "qualification input pin differs: {path}"
        );
        Ok(bytes)
    }
}

/// The admission digest must come from the independent, authenticated native
/// qualification job. This command assembles an unsigned proof; only the
/// approved workflow can authorize it. It does not sign an image or validate
/// Authenticode on the portable signing runner. It checks the exact bytes
/// against the reviewed output of the existing Windows signing owner.
pub fn produce_windows(
    signed_dir: &Path,
    evidence_dir: &Path,
    admission_sha256: Sha256Digest,
    invocation: Invocation,
    pins: IndependentPins,
) -> Result<Qualification> {
    let signed_root = OpenedDirectory::open(signed_dir)?;
    let evidence_root = OpenedDirectory::open(evidence_dir)?;
    let admission_bytes = read(&evidence_root, ADMISSION)?;
    ensure!(
        raw_digest(&admission_bytes) == admission_sha256,
        "reviewed scoring admission digest differs"
    );
    let admission: Admission = serde_json::from_slice(&admission_bytes)?;
    ensure!(
        admission.schema == ADMISSION_SCHEMA
            && admission.target == Target::WindowsX64
            && admission.release_tag == concat!("v", env!("CARGO_PKG_VERSION"))
            && admission.source_commit == invocation.source_commit
            && admission.source_tree == invocation.source_tree
            && (7..=8).contains(&admission.files.len()),
        "scoring admission is for a different candidate"
    );

    let catalog_bytes = admission.read(&evidence_root, CATALOG)?;
    let build_bytes = admission.read(&signed_root, BUILD)?;
    let install_bytes = admission.read(&signed_root, INSTALL)?;
    let signing_bytes = admission.read(&signed_root, SIGNING)?;
    let evidence_bytes = admission.read(&evidence_root, EVIDENCE)?;

    let lock_bytes = read(&evidence_root, RELEASE_LOCK)?;
    ensure!(
        raw_digest(&signing_bytes) == pins.signing,
        "signing receipt differs from hosted signing pin"
    );
    ensure!(
        raw_digest(&build_bytes) == pins.build,
        "build receipt differs from hosted build pin"
    );
    ensure!(
        raw_digest(&catalog_bytes) == pins.catalog,
        "catalog differs from reviewed candidate pin"
    );
    ensure!(
        raw_digest(&lock_bytes) == pins.release_lock,
        "scoring release lock differs from independent review pin"
    );
    let lock: ReleaseLock = serde_json::from_slice(&lock_bytes)?;
    lock.validate(&invocation, pins.catalog)?;
    let catalog = Catalog::decode(&catalog_bytes)?;
    let has_cpu = catalog
        .profiles
        .iter()
        .any(|profile| profile.runtime.backend == airk_core::workbench_scoring::Backend::Cpu);
    ensure!(
        has_cpu == lock.export_cpu.is_some()
            && admission.files.len() == 7 + usize::from(has_cpu)
            && admission.files.contains_key(CPU) == has_cpu,
        "CPU qualification export roster differs"
    );
    artifacts::verify_release_parts(&catalog)?;
    let windows: evidence::Windows = serde_json::from_slice(&evidence_bytes)?;
    let binding = PackageBinding {
        release_tag: admission.release_tag.clone(),
        source_commit: invocation.source_commit,
        source_tree: invocation.source_tree,
        run_id: invocation.run_id,
        run_attempt: invocation.run_attempt,
        target: admission.target,
        service: windows.service.clone(),
        client: windows.client.clone(),
        build_sha256: pins.build,
        catalog_sha256: pins.catalog,
    };
    let pair = artifacts::Pair::verify(
        &signed_root,
        &signing_bytes,
        &build_bytes,
        &install_bytes,
        &binding,
        &lock,
        false,
    )?;
    let dispositions = windows.validate(&binding, pins.signing, &catalog, &lock)?;

    let mut rows = Vec::with_capacity(catalog.profiles.len());
    for (profile, (disposition, measured_comparison)) in catalog.profiles.iter().zip(dispositions) {
        let (export_name, expected) = lock.export(profile.runtime.backend)?;
        let export = admission.read(&evidence_root, export_name)?;
        let export_bytes = export.as_slice();
        ensure!(
            expected == &pin(export_bytes),
            "reviewed export receipt differs"
        );
        artifacts::verify_export(export_bytes, profile)?;
        rows.push(QualificationRow {
            profile_id: profile.profile_id.clone(),
            profile_sha256: profile.digest()?,
            target: profile.target,
            backend: profile.runtime.backend,
            memory_class: profile.fit.memory_class(),
            disposition,
            measured_comparison,
            evidence: [
                (ADMISSION, admission_bytes.as_slice()),
                (export_name, export_bytes),
                (RELEASE_LOCK, lock_bytes.as_slice()),
                (SIGNING, signing_bytes.as_slice()),
                (EVIDENCE, evidence_bytes.as_slice()),
            ]
            .into_iter()
            .map(|(name, bytes)| NamedPin {
                name: name.into(),
                pin: pin(bytes),
            })
            .collect(),
        });
    }
    let proof = Qualification {
        schema: QUALIFICATION_SCHEMA.into(),
        binding,
        rows,
    };
    validate_qualification(&catalog_bytes, &proof.binding, Some(&proof))?;
    pair.recheck(&signed_root)?;
    Ok(proof)
}

#[cfg(test)]
mod tests;

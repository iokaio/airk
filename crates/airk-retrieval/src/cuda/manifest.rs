// SPDX-License-Identifier: Apache-2.0
use super::*;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
use airk_core::workbench_scoring::{Asset, AssetRole};
#[cfg(any(test, feature = "test-support", all(windows, target_arch = "x86_64")))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
pub(super) struct RuntimeFile {
    pub name: String,
    pub bytes: u64,
    pub sha256: Sha256Digest,
    pub imports: BTreeSet<String>,
    pub delay_imports: BTreeSet<String>,
}
#[cfg(any(test, feature = "test-support", all(windows, target_arch = "x86_64")))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
pub(super) struct RuntimeManifest {
    pub schema: String,
    pub ort_version: String,
    pub static_core_build: Sha256Digest,
    pub producer_name: String,
    pub producer_bytes: u64,
    pub producer_sha256: Sha256Digest,
    pub files: Vec<RuntimeFile>,
    pub load_order: Vec<String>,
    pub system_imports: BTreeSet<String>,
    pub fits: [(); 0],
}
#[cfg(any(test, feature = "test-support", all(windows, target_arch = "x86_64")))]
#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
fn name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value == value.to_ascii_lowercase()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && !value.contains("..")
}
#[cfg(any(test, feature = "test-support", all(windows, target_arch = "x86_64")))]
#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
fn validate_payload(
    files: &[RuntimeFile],
    load_order: &[String],
    system_imports: &BTreeSet<String>,
) -> Result<()> {
    ensure!(
        (2..=64).contains(&files.len()) && system_imports.len() <= 256,
        "CUDA closure capacity"
    );
    let mut names = BTreeSet::new();
    let mut total = 0u64;
    for file in files {
        ensure!(
            name(&file.name)
                && file.name.ends_with(".dll")
                && file.name != "onnxruntime.dll"
                && file.name != "nvcuda.dll"
                && file.bytes > 0
                && file.bytes <= 2u64 << 30
                && names.insert(file.name.clone()),
            "invalid or duplicate CUDA payload"
        );
        total = total
            .checked_add(file.bytes)
            .context("CUDA closure overflow")?;
        ensure!(
            total <= 8u64 << 30 && file.imports.len() <= 256 && file.delay_imports.len() <= 256,
            "CUDA closure byte/import capacity"
        );
    }
    ensure!(
        names.contains("onnxruntime_providers_shared.dll")
            && names.contains("onnxruntime_providers_cuda.dll"),
        "same-build provider pair missing"
    );
    ensure!(
        load_order.len() == names.len()
            && load_order.iter().cloned().collect::<BTreeSet<_>>() == names,
        "invalid CUDA load order"
    );
    ensure!(
        system_imports.iter().all(|v| name(v)
            && v.ends_with(".dll")
            && !names.contains(v)
            && v != "onnxruntime.dll"),
        "invalid system import closure"
    );
    for file in files {
        ensure!(
            file.imports
                .iter()
                .chain(&file.delay_imports)
                .all(|v| names.contains(v) || system_imports.contains(v)),
            "unresolved native DLL import"
        );
    }
    Ok(())
}

#[cfg(any(test, feature = "test-support", all(windows, target_arch = "x86_64")))]
#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
impl RuntimeManifest {
    #[cfg(any(test, feature = "test-support", all(windows, target_arch = "x86_64")))]
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == "airk.native.cuda-runtime-manifest/1" && self.ort_version == "1.30.0",
            "unknown CUDA runtime manifest"
        );
        ensure!(
            self.static_core_build == self.producer_sha256
                && name(&self.producer_name)
                && self.producer_bytes > 0
                && self.producer_bytes <= 16 << 20,
            "producer/static-core closure mismatch"
        );
        validate_payload(&self.files, &self.load_order, &self.system_imports)?;
        Ok(())
    }
    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    pub fn approved(bytes: &[u8]) -> Result<(Self, Sha256Digest)> {
        let approved = option_env!("AIRK_APPROVED_CUDA_MANIFEST_SHA256")
            .context(RuntimeUnavailable::new("manifest approval not compiled"))?;
        let static_build = option_env!("AIRK_STATIC_CUDA_BUILD_SHA256")
            .context(RuntimeUnavailable::new("static build provenance absent"))?;
        let digest = Sha256Digest::from_bytes(Sha256::digest(bytes).into());
        ensure!(
            digest.to_string() == approved,
            "unapproved runtime manifest bytes"
        );
        let value: Self = serde_json::from_slice(bytes)?;
        value.validate()?;
        ensure!(
            value.static_core_build.to_string() == static_build,
            "GPU DLLs differ from linked static runtime build"
        );
        Ok((value, digest))
    }
}
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProductRuntimeManifest {
    pub schema: String,
    pub ort_version: String,
    pub static_core_build: Sha256Digest,
    pub provenance: Asset,
    pub files: Vec<RuntimeFile>,
    pub load_order: Vec<String>,
    pub system_imports: BTreeSet<String>,
    pub requirements: [(); 0],
}
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
impl ProductRuntimeManifest {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == "airk.native.cuda-runtime-manifest/2"
                && self.ort_version == "1.30.0"
                && self.static_core_build != Sha256Digest::from_bytes([0; 32]),
            "unknown product CUDA runtime"
        );
        ensure!(
            self.provenance.name == "airk-cuda-build-provenance.json"
                && self.provenance.role == AssetRole::Notice
                && self.provenance.bytes > 0
                && self.provenance.bytes <= 1 << 20
                && self.provenance.sha256 != Sha256Digest::from_bytes([0; 32]),
            "product runtime requires exact public provenance asset"
        );
        validate_payload(&self.files, &self.load_order, &self.system_imports)?;
        Ok(())
    }
}
// Unsupported production targets cannot construct a native runtime descriptor.
// Keep its read type for shared eligibility APIs without inventing runtime values.
#[derive(Clone, Debug)]
#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
pub(super) enum RuntimeDescriptor {
    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    // Windows-only descriptors are compiled into Linux unit tests but unused there.
    #[cfg_attr(all(test, not(windows)), allow(dead_code))]
    Scientific(RuntimeManifest),
    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    // Windows-only descriptors are compiled into Linux unit tests but unused there.
    #[cfg_attr(all(test, not(windows)), allow(dead_code))]
    Product(ProductRuntimeManifest),
}
#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
impl RuntimeDescriptor {
    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    pub fn parse(raw: &[u8]) -> Result<Self> {
        ensure!(raw.len() <= 128 << 10, "runtime descriptor byte cap");
        let head: serde_json::Value = serde_json::from_slice(raw)?;
        match head["schema"].as_str() {
            Some("airk.native.cuda-runtime-manifest/1") => {
                let value: RuntimeManifest = serde_json::from_slice(raw)?;
                value.validate()?;
                Ok(Self::Scientific(value))
            }
            Some("airk.native.cuda-runtime-manifest/2") => {
                let value: ProductRuntimeManifest = serde_json::from_slice(raw)?;
                value.validate()?;
                Ok(Self::Product(value))
            }
            _ => anyhow::bail!("unknown CUDA runtime descriptor schema"),
        }
    }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")))]
    pub fn build(&self) -> Sha256Digest {
        #[cfg(not(any(test, all(windows, target_arch = "x86_64"))))]
        {
            match *self {}
        }
        #[cfg(any(test, all(windows, target_arch = "x86_64")))]
        {
            match self {
                Self::Scientific(v) => v.static_core_build,
                Self::Product(v) => v.static_core_build,
            }
        }
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn files(&self) -> &[RuntimeFile] {
        match self {
            Self::Scientific(v) => &v.files,
            Self::Product(v) => &v.files,
        }
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn load_order(&self) -> &[String] {
        match self {
            Self::Scientific(v) => &v.load_order,
            Self::Product(v) => &v.load_order,
        }
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn system_imports(&self) -> &BTreeSet<String> {
        match self {
            Self::Scientific(v) => &v.system_imports,
            Self::Product(v) => &v.system_imports,
        }
    }
    // Windows-only descriptors are compiled into Linux unit tests but unused there.
    #[cfg_attr(all(test, not(windows)), allow(dead_code))]
    pub fn is_product(&self) -> bool {
        #[cfg(not(any(test, all(windows, target_arch = "x86_64"))))]
        {
            match *self {}
        }
        #[cfg(any(test, all(windows, target_arch = "x86_64")))]
        {
            matches!(self, Self::Product(_))
        }
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn approved(raw: &[u8]) -> Result<(Self, Sha256Digest)> {
        let approved = option_env!("AIRK_APPROVED_CUDA_MANIFEST_SHA256")
            .context(RuntimeUnavailable::new("manifest approval not compiled"))?;
        let build = option_env!("AIRK_STATIC_CUDA_BUILD_SHA256")
            .context(RuntimeUnavailable::new("static build provenance absent"))?;
        let digest = Sha256Digest::from_bytes(Sha256::digest(raw).into());
        ensure!(
            digest.to_string() == approved,
            "unapproved runtime manifest bytes"
        );
        let value = Self::parse(raw)?;
        // Keep scientific compiled approval on its exact original owner path.
        if matches!(&value, Self::Scientific(_)) {
            let (legacy, digest) = RuntimeManifest::approved(raw)?;
            return Ok((Self::Scientific(legacy), digest));
        }
        ensure!(
            value.build().to_string() == build,
            "GPU closure differs from linked static build"
        );
        Ok((value, digest))
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
pub(super) mod linux;
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
pub(super) use linux::Descriptor as NativeRuntimeDescriptor;

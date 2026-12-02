// SPDX-License-Identifier: Apache-2.0
use super::*;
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
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct VariantFit {
    pub manifest: Sha256Digest,
    pub execution_identity: String,
    pub cold_peak_bytes: u64,
    pub warm_extra_bytes: u64,
    pub headroom_bytes: u64,
    pub host_warm_extra_bytes: u64,
    pub evidence: DeviceEvidence,
    pub adapter_uuid: [u8; 16],
    pub driver_api_version: i32,
    pub driver_image_sha256: Sha256Digest,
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
    pub fits: Vec<VariantFit>,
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
        ensure!(self.fits.len() <= 16, "CUDA scientific fit capacity");
        validate_payload(&self.files, &self.load_order, &self.system_imports)?;
        let mut manifests = BTreeSet::new();
        for fit in &self.fits {
            ensure!(
                manifests.insert(fit.manifest) && !fit.execution_identity.is_empty(),
                "duplicate CUDA fit"
            );
            DeviceCapacityPlan::new(
                fit.cold_peak_bytes,
                fit.warm_extra_bytes,
                fit.headroom_bytes,
            )?;
            ensure!(
                fit.adapter_uuid != [0; 16]
                    && fit.driver_api_version >= 12080
                    && fit.evidence.numerical != fit.evidence.resources
                    && fit.evidence.numerical != fit.evidence.placement
                    && fit.evidence.resources != fit.evidence.placement
                    && [
                        fit.evidence.numerical,
                        fit.evidence.resources,
                        fit.evidence.placement,
                        fit.driver_image_sha256
                    ]
                    .iter()
                    .all(|v| *v != Sha256Digest::from_bytes([0; 32]))
                    && fit.evidence.target == super::super::current_target()
                    && fit.evidence.execution_identity == fit.execution_identity,
                "invalid native GPU evidence/host phase fit"
            );
        }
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
#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
pub fn compatibility_policy_digest() -> Sha256Digest {
    airk_core::identity::framed_digest(b"airk.native.cuda.compatibility/1",&[b"windows-x64;ort1.30;single-static-core;api22;cuda-driver-primary-context;sm=86;driver-api>=12080"])
}
pub fn provider_options_digest() -> Sha256Digest {
    airk_core::identity::framed_digest(b"airk.native.cuda.provider-options/1",&[b"cuda-only;error-on-failure;disable-cpu-fallback=1;tf32=0;cuda-graph=0;arena=declared-cold-peak;cpu-score-output;synchronize=ORT-default+primary-context"])
}
pub fn math_policy_digest() -> Sha256Digest {
    airk_core::identity::framed_digest(
        b"airk.native.cuda.math-policy/1",
        &[b"fp32;tf32=0;original-six-input-and-scores-abi;unchanged-numeric-limits"],
    )
}

/// Product requirements are compiled data; they are not a live device permit.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct VariantRequirement {
    pub manifest: Sha256Digest,
    pub execution_identity: String,
    pub target: String,
    pub compute_capabilities: Vec<[u32; 2]>,
    pub minimum_driver_api: i32,
    pub cold_peak_limit_bytes: u64,
    pub warm_extra_limit_bytes: u64,
    pub headroom_bytes: u64,
    pub host_warm_extra_limit_bytes: u64,
    pub artifact_evidence: DeviceEvidence,
    pub acceptance_fixture: airk_core::arbiter::Asset,
}
impl VariantRequirement {
    fn compute_class(&self) -> Option<[u32; 2]> {
        let [class] = self.compute_capabilities.as_slice() else {
            return None;
        };
        product_compatibility_policy(*class).map(|_| *class)
    }

    #[cfg(any(
        test,
        not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
    ))]
    pub fn compatibility_policy_digest(&self) -> Result<Sha256Digest> {
        let [major, minor] = self
            .compute_class()
            .context("invalid product compute class")?;
        product_compatibility_policy_digest_for(i32::try_from(major)?, i32::try_from(minor)?)
    }

    pub fn matches_adapter_class(&self, id: &AdapterIdentity) -> bool {
        id.uuid != [0; 16]
            && id.driver_image_sha256 != Sha256Digest::from_bytes([0; 32])
            && id.dedicated_memory
            && self.compute_class().is_some_and(|[major, minor]| {
                u32::try_from(id.compute_major) == Ok(major)
                    && u32::try_from(id.compute_minor) == Ok(minor)
            })
            && id.driver_api_version >= self.minimum_driver_api
    }

    pub fn supports(&self, id: &AdapterIdentity) -> Result<()> {
        ensure!(
            self.matches_adapter_class(id),
            "actual native product architecture/driver/memory-pool unsupported"
        );
        let required = self
            .cold_peak_limit_bytes
            .checked_add(self.headroom_bytes)
            .context("declared product capacity overflow")?;
        if required > id.physical_total_bytes {
            return Err(capacity_fault("actual native physical VRAM cannot cover qualified declared requirement plus headroom".into()));
        }
        Ok(())
    }
}
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProductRuntimeManifest {
    pub schema: String,
    pub ort_version: String,
    pub static_core_build: Sha256Digest,
    pub provenance: airk_core::arbiter::Asset,
    pub files: Vec<RuntimeFile>,
    pub load_order: Vec<String>,
    pub system_imports: BTreeSet<String>,
    pub requirements: Vec<VariantRequirement>,
}
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
impl ProductRuntimeManifest {
    pub fn validate(&self) -> Result<()> {
        use airk_core::arbiter::AssetRole;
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
        ensure!(
            self.requirements.len() <= 16,
            "product CUDA requirement capacity"
        );
        let mut seen = BTreeSet::new();
        for row in &self.requirements {
            ensure!(
                seen.insert(row.manifest)
                    && row.manifest != Sha256Digest::from_bytes([0; 32])
                    && !row.execution_identity.is_empty()
                    && row.execution_identity.len() <= 512,
                "duplicate/invalid product variant"
            );
            ensure!(
                row.target == "x86_64-pc-windows-msvc"
                    && row.compute_class().is_some()
                    && row.minimum_driver_api >= 12080,
                "unqualified native target/SM/driver requirements"
            );
            DeviceCapacityPlan::new(
                row.cold_peak_limit_bytes,
                row.warm_extra_limit_bytes,
                row.headroom_bytes,
            )?;
            let e = &row.artifact_evidence;
            ensure!(
                e.target == row.target
                    && e.execution_identity == row.execution_identity
                    && e.numerical != e.resources
                    && e.numerical != e.placement
                    && e.resources != e.placement
                    && [e.numerical, e.resources, e.placement]
                        .iter()
                        .all(|v| *v != Sha256Digest::from_bytes([0; 32])),
                "invalid scoped artifact evidence"
            );
            let f = &row.acceptance_fixture;
            ensure!(
                f.role == AssetRole::Fixture
                    && name(&f.name)
                    && f.bytes > 0
                    && f.bytes <= 16 << 20
                    && f.sha256 != Sha256Digest::from_bytes([0; 32]),
                "complete independent eligibility fixture required"
            );
        }
        Ok(())
    }

    pub(super) fn validate_architectures(&self, architectures: &[[u32; 2]]) -> Result<()> {
        ensure!(
            self.requirements.iter().all(|row| row
                .compute_class()
                .is_some_and(|class| architectures.contains(&class))),
            "product compute class is absent from authenticated build architectures"
        );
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
    Scientific(RuntimeManifest),
    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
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
    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    pub fn product_has_adapter_class(&self, id: &AdapterIdentity) -> bool {
        match self {
            Self::Scientific(_) => false,
            Self::Product(value) => value
                .requirements
                .iter()
                .any(|row| row.matches_adapter_class(id)),
        }
    }

    pub fn fits(&self) -> Result<&[VariantFit]> {
        #[cfg(not(any(test, all(windows, target_arch = "x86_64"))))]
        {
            match *self {}
        }
        #[cfg(any(test, all(windows, target_arch = "x86_64")))]
        {
            match self {
                Self::Scientific(v) => Ok(&v.fits),
                Self::Product(_) => anyhow::bail!("product requirements cannot be scientific fits"),
            }
        }
    }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")))]
    pub fn requirement(&self, profile: &Profile) -> Result<&VariantRequirement> {
        #[cfg(not(any(test, all(windows, target_arch = "x86_64"))))]
        {
            let _ = profile;
            match *self {}
        }
        #[cfg(any(test, all(windows, target_arch = "x86_64")))]
        {
            let Self::Product(v) = self else {
                anyhow::bail!("scientific reference fit cannot grant product eligibility")
            };
            let identity = profile.device_execution_identity()?;
            let row = v
                .requirements
                .iter()
                .find(|r| r.manifest == profile.manifest && r.execution_identity == identity)
                .context("product variant has no compiled conservative requirements")?;
            ensure!(
                row.target == super::super::current_target()
                    && row.host_warm_extra_limit_bytes <= profile.memory_reservation_bytes
                    && profile.assets.iter().any(|a| a == &row.acceptance_fixture),
                "product host/fixture/target requirements differ from profile"
            );
            ensure!(
                matches!(&profile.device_execution.as_ref().context("CPU product profile")?.memory,DeviceMemory::Dedicated{required_peak_bytes,headroom_bytes} if *required_peak_bytes==row.cold_peak_limit_bytes&&*headroom_bytes==row.headroom_bytes),
                "product conservative bounds differ from immutable profile"
            );
            Ok(row)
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
const PRODUCT_SM86_POLICY: &[u8] = b"windows-x64;sm=86;dedicated;driver-api>=12080;signed-held-driver-and-module-closure;qualified-conservative-bounds;actual-load-final-map-independent-one-pass-numeric-sync;original-management-deadline;no-user-g4-or-permit";

fn product_compatibility_policy(class: [u32; 2]) -> Option<&'static [u8]> {
    match class {
        [8, 6] => Some(PRODUCT_SM86_POLICY),
        [8, 9] => Some(b"windows-x64;sm=89;dedicated;driver-api>=12080;signed-held-driver-and-module-closure;qualified-conservative-bounds;actual-load-final-map-independent-one-pass-numeric-sync;original-management-deadline;no-user-g4-or-permit"),
        [12, 0] => Some(b"windows-x64;sm=120;dedicated;driver-api>=12080;signed-held-driver-and-module-closure;qualified-conservative-bounds;actual-load-final-map-independent-one-pass-numeric-sync;original-management-deadline;no-user-g4-or-permit"),
        _ => None,
    }
}

#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
pub(super) fn product_compatibility_policy_digest_for(
    major: i32,
    minor: i32,
) -> Result<Sha256Digest> {
    let class = [u32::try_from(major)?, u32::try_from(minor)?];
    let policy = product_compatibility_policy(class).context("unsupported native product class")?;
    Ok(airk_core::identity::framed_digest(
        b"airk.native.cuda.compatibility/2",
        &[policy],
    ))
}

#[cfg(any(
    test,
    not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))
))]
pub fn product_compatibility_policy_digest() -> Sha256Digest {
    airk_core::identity::framed_digest(b"airk.native.cuda.compatibility/2", &[PRODUCT_SM86_POLICY])
}

#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
pub(super) mod linux;
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
pub(super) use linux::Descriptor as NativeRuntimeDescriptor;

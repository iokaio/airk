// SPDX-License-Identifier: Apache-2.0
//! Model-independent Workbench Qwen profile and release-proof contracts.

use crate::{
    arbiter::{Asset, AssetDownload, AssetPart, AssetRole},
    identity::{Sha256Digest, framed_digest},
};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fmt};

mod control;
mod proof;
pub use control::{Availability, CONTEXT_KEY, Request, RouteStatus, SEARCH_KEY, Status};
pub use proof::{
    Comparison, ComparisonPolicy, Disposition, MeasuredComparison, PackageBinding, Qualification,
    QualificationRow, SCHEMA as QUALIFICATION_SCHEMA, validate_qualification,
};

#[cfg(test)]
mod tests;

pub const CATALOG_SCHEMA: &str = "airk.workbench.scoring-catalog/1";
pub const PROFILE_DOMAIN: &[u8] = b"airk.workbench.scoring-profile/1";
pub const TASK: &str = "airk.workbench.passage-relevance/1";
pub const READOUT: &str = "qwen_no_yes_logits/1";
pub const PUBLISHER: &str = "Qwen/Qwen3-Reranker-4B";
pub const SOURCE_REVISION: &str = "22e683669bc0f0bd69640a1354a6d0aebcfeede5";

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[schemars(rename = "WorkbenchScoringTarget")]
pub enum Target {
    #[serde(rename = "x86_64-pc-windows-msvc")]
    WindowsX64,
    #[serde(rename = "x86_64-unknown-linux-gnu")]
    LinuxX64,
    #[serde(rename = "aarch64-apple-darwin")]
    MacArm64,
    #[serde(rename = "x86_64-apple-darwin")]
    MacX64,
}

impl Target {
    pub const HOST: Option<Self> =
        if cfg!(all(windows, target_arch = "x86_64", target_env = "msvc")) {
            Some(Self::WindowsX64)
        } else if cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )) {
            Some(Self::LinuxX64)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Self::MacArm64)
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            Some(Self::MacX64)
        } else {
            None
        };

    pub const fn triple(self) -> &'static str {
        match self {
            Self::WindowsX64 => "x86_64-pc-windows-msvc",
            Self::LinuxX64 => "x86_64-unknown-linux-gnu",
            Self::MacArm64 => "aarch64-apple-darwin",
            Self::MacX64 => "x86_64-apple-darwin",
        }
    }
}

impl fmt::Display for Target {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.triple())
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[schemars(rename = "WorkbenchScoringVendor")]
#[serde(rename_all = "snake_case")]
pub enum Vendor {
    Nvidia,
    Radeon,
    Intel,
    Apple,
    Other,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[schemars(rename = "WorkbenchScoringBackend")]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Cuda,
    D3d12,
    Vulkan,
    Metal,
}

/// Resolve by adapter first. The availability of other rows never changes this route.
pub const fn backend(target: Target, vendor: Vendor) -> Backend {
    match (target, vendor) {
        (Target::WindowsX64 | Target::LinuxX64, Vendor::Nvidia) => Backend::Cuda,
        (Target::WindowsX64, _) => Backend::D3d12,
        (Target::LinuxX64, _) => Backend::Vulkan,
        (Target::MacArm64 | Target::MacX64, _) => Backend::Metal,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilePin {
    pub bytes: u64,
    pub sha256: Sha256Digest,
}

impl FilePin {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.bytes > 0 && nonzero(self.sha256),
            "invalid scoring file pin"
        );
        Ok(())
    }
}

pub(super) fn nonzero(digest: Sha256Digest) -> bool {
    digest.as_bytes().iter().any(|byte| *byte != 0)
}

pub(super) fn safe_label(label: &str, maximum: usize) -> bool {
    !label.is_empty()
        && label.len() <= maximum
        && label != "."
        && label != ".."
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedPin {
    pub name: String,
    pub pin: FilePin,
}

fn validate_pins(pins: &[NamedPin]) -> Result<()> {
    ensure!(
        !pins.is_empty() && pins.len() <= 128,
        "invalid scoring pin count"
    );
    ensure!(
        pins.windows(2).all(|pair| pair[0].name < pair[1].name),
        "unsorted or duplicate scoring pins"
    );
    for file in pins {
        ensure!(safe_label(&file.name, 192), "invalid scoring file name");
        file.pin.validate()?;
    }
    Ok(())
}

const SOURCE_FILES: [(&str, u64, Option<&str>); 12] = [
    (
        "LICENSE",
        11357,
        Some("c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4"),
    ),
    ("chat_template.jinja", 741, None),
    ("config.json", 727, None),
    ("generation_config.json", 214, None),
    ("merges.txt", 1671853, None),
    (
        "model-00001-of-00002.safetensors",
        4058781760,
        Some("cf2e87cbf71fa628961532232e04dd6c19702a0a057f5e2aff95ea1aca4fd488"),
    ),
    (
        "model-00002-of-00002.safetensors",
        3984833200,
        Some("78946d22b7f6456ea7a5358dbdf3982de36c5bac1f166a5fd58e18e31db8048a"),
    ),
    ("model.safetensors.index.json", 32819, None),
    ("special_tokens_map.json", 613, None),
    (
        "tokenizer.json",
        11422654,
        Some("aeb13307a71acd8fe81861d94ad54ab689df773318809eed3cbe794b4492dae4"),
    ),
    ("tokenizer_config.json", 9706, None),
    ("vocab.json", 2776833, None),
];

fn validate_source(pins: &[NamedPin], tokenizer: Sha256Digest) -> Result<()> {
    validate_pins(pins)?;
    ensure!(
        pins.len() == SOURCE_FILES.len(),
        "incomplete scoring checkpoint"
    );
    for (pin, (name, bytes, expected_sha)) in pins.iter().zip(SOURCE_FILES) {
        ensure!(
            pin.name == name
                && pin.pin.bytes == bytes
                && expected_sha
                    .map(str::parse::<Sha256Digest>)
                    .transpose()?
                    .is_none_or(|sha| sha == pin.pin.sha256)
                && (name != "tokenizer.json" || pin.pin.sha256 == tokenizer),
            "scoring checkpoint source pin differs"
        );
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterFit {
    pub class: String,
    pub vendor: Vendor,
    pub device_id: String,
    pub driver: String,
    pub unified: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryClass {
    Discrete,
    Shared,
}

impl AdapterFit {
    pub const fn memory_class(&self) -> MemoryClass {
        if self.unified {
            MemoryClass::Shared
        } else {
            MemoryClass::Discrete
        }
    }

    pub const fn backend(&self, target: Target) -> Backend {
        if matches!(target, Target::WindowsX64) && self.unified {
            Backend::D3d12
        } else {
            backend(target, self.vendor)
        }
    }
}

pub const SHARED_MEMORY_SAFETY_MARGIN: u64 = 2 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryFitRefusal {
    SharedBudgetUnavailable,
    InsufficientSharedMemory,
    InsufficientDiscreteMemory,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    pub backend: Backend,
    pub runtime_build_sha256: Sha256Digest,
    pub provider_build_sha256: Sha256Digest,
    pub abi_sha256: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub max_candidates: u8,
    pub max_pair_tokens: u16,
    pub max_total_tokens: u16,
    pub warm_ms: u32,
    pub cold_ms: u32,
    pub min_free_device_bytes: u64,
    pub min_free_host_bytes: u64,
    pub max_peak_device_bytes: u64,
    pub max_peak_host_bytes: u64,
    pub peak_disk_bytes: u64,
}

impl Limits {
    /// The OS/provider budget and available system memory are independent
    /// ceilings. Keep the safety margin in both by taking their minimum.
    pub fn memory_fit(
        &self,
        class: MemoryClass,
        free_device: u64,
        free_host: u64,
        shared_budget: Option<u64>,
    ) -> std::result::Result<(), MemoryFitRefusal> {
        if class == MemoryClass::Shared {
            let budget = shared_budget.ok_or(MemoryFitRefusal::SharedBudgetUnavailable)?;
            let usable = budget.min(free_host);
            if usable < self.min_free_host_bytes
                || usable.saturating_sub(SHARED_MEMORY_SAFETY_MARGIN) < self.max_peak_host_bytes
            {
                return Err(MemoryFitRefusal::InsufficientSharedMemory);
            }
        } else if free_device < self.min_free_device_bytes || free_host < self.min_free_host_bytes {
            return Err(MemoryFitRefusal::InsufficientDiscreteMemory);
        }
        Ok(())
    }

    fn validate(&self, unified: bool) -> Result<()> {
        ensure!(
            (1..=8).contains(&self.max_candidates)
                && (1..=1024).contains(&self.max_pair_tokens)
                && u16::from(self.max_candidates) * self.max_pair_tokens <= self.max_total_tokens
                && self.max_total_tokens <= 8192
                && (1..=2000).contains(&self.warm_ms)
                && (self.warm_ms..=10_000).contains(&self.cold_ms)
                && self.peak_disk_bytes > 0
                && self.max_peak_host_bytes > 0
                && self.max_peak_host_bytes < self.min_free_host_bytes
                && if unified {
                    self.min_free_device_bytes == 0 && self.max_peak_device_bytes == 0
                } else {
                    self.max_peak_device_bytes > 0
                        && self.max_peak_device_bytes < self.min_free_device_bytes
                },
            "invalid scoring limits"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoringAsset {
    pub asset: Asset,
    pub parts: Vec<AssetPart>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub profile_id: String,
    pub publisher: String,
    pub source_revision: String,
    pub source: Vec<NamedPin>,
    pub exporter_sha256: Sha256Digest,
    pub tokenizer_sha256: Sha256Digest,
    pub compiler_sha256: Sha256Digest,
    pub target: Target,
    pub fit: AdapterFit,
    pub runtime: Runtime,
    pub task: String,
    pub readout: String,
    pub policy_sha256: Sha256Digest,
    pub limits: Limits,
    pub assets: Vec<ScoringAsset>,
    pub notices: Vec<NamedPin>,
}

impl Profile {
    pub fn id(target: Target, provider: Backend, adapter_class: &str) -> String {
        match provider {
            Backend::Cuda => format!("workbench-qwen3-reranker-4b-cuda-w8-fp16-{target}-v1"),
            webgpu => {
                let name = match webgpu {
                    Backend::D3d12 => "d3d12",
                    Backend::Vulkan => "vulkan",
                    Backend::Metal => "metal",
                    Backend::Cuda => unreachable!(),
                };
                format!(
                    "workbench-qwen3-reranker-4b-webgpu-w4-fp16-{target}-{name}-{adapter_class}-v1"
                )
            }
        }
    }

    pub fn digest(&self) -> Result<Sha256Digest> {
        self.validate()?;
        Ok(framed_digest(PROFILE_DOMAIN, &[&serde_json::to_vec(self)?]))
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.publisher == PUBLISHER
                && self.source_revision == SOURCE_REVISION
                && self.task == TASK
                && self.readout == READOUT,
            "unsupported scoring source, task or readout"
        );
        ensure!(
            safe_label(&self.fit.class, 32)
                && safe_label(&self.fit.device_id, 64)
                && safe_label(&self.fit.driver, 96)
                && self.runtime.backend == self.fit.backend(self.target)
                && self.profile_id == Self::id(self.target, self.runtime.backend, &self.fit.class),
            "scoring target, provider or profile identity differs"
        );
        ensure!(
            [
                self.exporter_sha256,
                self.tokenizer_sha256,
                self.compiler_sha256,
                self.policy_sha256,
                self.runtime.runtime_build_sha256,
                self.runtime.provider_build_sha256,
                self.runtime.abi_sha256
            ]
            .into_iter()
            .all(nonzero),
            "incomplete scoring build pins"
        );
        validate_source(&self.source, self.tokenizer_sha256)?;
        validate_pins(&self.notices)?;
        self.limits.validate(self.fit.unified)?;
        self.validate_assets()
    }

    fn validate_assets(&self) -> Result<()> {
        ensure!(
            !self.assets.is_empty()
                && self.assets.len() <= 128
                && self
                    .assets
                    .windows(2)
                    .all(|pair| pair[0].asset.name < pair[1].asset.name),
            "invalid scoring asset roster"
        );
        for entry in &self.assets {
            let asset = &entry.asset;
            ensure!(
                safe_label(&asset.name, 192)
                    && (1..=16u64 << 30).contains(&asset.bytes)
                    && nonzero(asset.sha256)
                    && !matches!(asset.role, AssetRole::Fixture | AssetRole::Calibration),
                "invalid scoring asset pin"
            );
            AssetDownload {
                asset_name: asset.name.clone(),
                parts: entry.parts.clone(),
            }
            .source_count()?;
            let mut bytes = 0_u64;
            for part in &entry.parts {
                ensure!(nonzero(part.sha256), "invalid scoring part pin");
                bytes = bytes
                    .checked_add(part.bytes)
                    .ok_or_else(|| anyhow::anyhow!("scoring part byte overflow"))?;
            }
            ensure!(
                bytes == asset.bytes
                    && (entry.parts.len() != 1 || entry.parts[0].sha256 == asset.sha256),
                "scoring asset differs from its ordered parts"
            );
        }
        for role in [
            AssetRole::Model,
            AssetRole::ExternalWeights,
            AssetRole::Tokenizer,
            AssetRole::Compiler,
            AssetRole::Notice,
        ] {
            ensure!(
                self.assets.iter().any(|entry| entry.asset.role == role),
                "incomplete scoring asset closure"
            );
        }
        ensure!(
            self.assets
                .iter()
                .any(|entry| entry.asset.role == AssetRole::Tokenizer
                    && entry.asset.bytes == 11_422_654
                    && entry.asset.sha256 == self.tokenizer_sha256)
                && self
                    .assets
                    .iter()
                    .any(|entry| entry.asset.role == AssetRole::Compiler
                        && entry.asset.sha256 == self.compiler_sha256),
            "scoring compiler or tokenizer asset pin differs"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub schema: String,
    pub release_tag: String,
    pub target: Target,
    pub profiles: Vec<Profile>,
    pub unverified_radeon: bool,
    pub unverified_shared_memory: bool,
}

impl Catalog {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= 2 * 1024 * 1024,
            "scoring catalog exceeds bound"
        );
        let catalog: Self = serde_json::from_slice(bytes)?;
        catalog.validate()?;
        Ok(catalog)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == CATALOG_SCHEMA
                && self.release_tag.starts_with('v')
                && safe_label(&self.release_tag, 64)
                && self.profiles.len() <= 64
                && self
                    .profiles
                    .windows(2)
                    .all(|pair| pair[0].profile_id < pair[1].profile_id),
            "unsupported scoring catalog or unordered profile roster"
        );
        let mut fits = BTreeSet::new();
        for profile in &self.profiles {
            profile.validate()?;
            ensure!(
                !self.unverified_shared_memory || !profile.fit.unified,
                "unverified shared-memory target cannot advertise a scoring offer"
            );
            ensure!(
                !self.unverified_radeon || profile.fit.vendor != Vendor::Radeon,
                "unverified Radeon target cannot advertise a Radeon scoring offer"
            );
            ensure!(
                profile.target == self.target
                    && fits.insert((
                        &profile.fit.class,
                        profile.fit.vendor,
                        profile.runtime.backend
                    )),
                "duplicate or cross-target scoring profile"
            );
        }
        Ok(())
    }
}

pub fn raw_digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

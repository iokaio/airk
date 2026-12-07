// SPDX-License-Identifier: Apache-2.0
//! Workbench scoring policy and signed gte delivery contracts.

use crate::identity::Sha256Digest;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

mod assets;
mod bundle;
mod control;

pub use assets::{Asset, AssetRole};
pub use bundle::*;
pub use control::{
    Availability, CONTEXT_KEY, ContextCandidate, ContextScoring, ContextSelection,
    ContextTruncation, ReadRefusal, Request, RouteStatus, SEARCH_KEY, SEARCH_SCORING_META,
    STATUS_SCHEMA, ScoredSearchPosition, ScoringUse, SearchScoring, Status, Verification,
    coverage_notes,
};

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
    Cpu,
    Cuda,
    D3d12,
    Vulkan,
    Metal,
}

pub fn raw_digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

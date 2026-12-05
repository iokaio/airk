// SPDX-License-Identifier: Apache-2.0
//! File roles shared by existing native GPU runtime manifests.

use crate::identity::Sha256Digest;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssetRole {
    Model,
    ExternalWeights,
    Tokenizer,
    Compiler,
    Calibration,
    Notice,
    Fixture,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub name: String,
    pub role: AssetRole,
    pub bytes: u64,
    pub sha256: Sha256Digest,
}

// SPDX-License-Identifier: Apache-2.0
//! Best-effort owner observation. Never a policy record or a read authority.
use crate::{
    identity::Incarnation,
    index_catalog::{CatalogRevision, IndexId},
    location_selection::Location,
};
use serde::{Deserialize, Serialize};

pub const MAX_MISSING_EXCLUSION_PATHS: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MissingExclusionsRequest {
    pub index_id: IndexId,
    pub namespace: Incarnation,
    #[schemars(with = "u64")]
    pub expected_catalog_revision: CatalogRevision,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MissingExclusions {
    /// Number of confirmed misses. A lower bound when the observation is truncated.
    pub total: usize,
    pub truncated: bool,
    pub paths: Vec<Location>,
}

/// What became of excluded folders, seen on the disk at this moment. It names
/// places that the index leaves out, so only the owner's own reply holds it,
/// never a group page or a reply to an agent (Decision 210).
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenamedExclusions {
    /// Folders that lie elsewhere in their source folder and stay excluded.
    pub renamed_total: usize,
    /// Folders that AIRK could not find again after a rename.
    pub untracked_total: usize,
    /// Folders that are missing in a restored or replaced source folder. AIRK
    /// does not update the index while there is one.
    pub unplaced_total: usize,
    /// A list is shorter than its number, or a number can be too small.
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<RenamedFolder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub untracked: Vec<Location>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unplaced: Vec<Location>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenamedFolder {
    /// The path of the exclusion.
    pub from: Location,
    /// Where the folder lies now, relative to the same source folder.
    pub to: String,
}

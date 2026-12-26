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

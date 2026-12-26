// SPDX-License-Identifier: Apache-2.0
//! The folders that AIRK leaves out of an index for its size: what a worker
//! measured for the policy, and what the index status lists from it.
use super::{DenyRule, SourcePolicy, validate_root_path};
use crate::{
    identity::Sha256Digest,
    index_catalog::{CatalogRevision, relative_path},
    index_omissions::{MAX_PATH_BYTES, indexed},
    size_exclusions::{MAX_OVERSIZED_FOLDERS, OversizedFolder, SizeLimit},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

/// The most folders that one index status lists.
pub const MAX_LISTED_FOLDERS: usize = 16;

/// One folder. Its path is spelled as the index spells it. The numbers are
/// those of [`crate::size_exclusions::SizeExclusion`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeftOutFolder {
    pub path: String,
    pub limit: SizeLimit,
    pub allowed: u64,
    pub measured: u64,
    pub source_bytes: u64,
    pub files: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extracted_bytes: Option<u64>,
}

/// `left_out_for_size` of an index status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeftOutForSize {
    /// Every folder that was left out, also where `folders` is cut.
    pub total: u64,
    pub truncated: bool,
    /// The largest first.
    pub folders: Vec<LeftOutFolder>,
}

impl LeftOutFolder {
    /// The folder of `rule` in `policy`. None if the rule was not made for size.
    pub fn of(policy: &SourcePolicy, rule: &DenyRule) -> Option<Self> {
        let size = rule.size?;
        let alias = policy
            .roots
            .iter()
            .find(|root| root.id == rule.source_root_id && !root.owner)
            .and_then(|root| root.aliases.first());
        Some(Self {
            path: indexed(alias.map_or("", String::as_str), &rule.path),
            limit: size.limit,
            allowed: size.allowed,
            measured: size.measured,
            source_bytes: size.source_bytes,
            files: size.files,
            extracted_bytes: size.extracted_bytes,
        })
    }
}

impl LeftOutForSize {
    /// None if AIRK left nothing out of the index of this policy.
    pub fn of(policy: &SourcePolicy) -> Option<Self> {
        let rules = largest_first(&policy.denies);
        let total = rules.len();
        let mut bytes = 0usize;
        let folders: Vec<_> = rules
            .into_iter()
            .filter_map(|rule| LeftOutFolder::of(policy, rule))
            .take(MAX_LISTED_FOLDERS)
            .take_while(|folder| {
                bytes = bytes.saturating_add(folder.path.len());
                bytes <= MAX_PATH_BYTES
            })
            .collect();
        (total > 0).then_some(Self {
            total: total as u64,
            truncated: folders.len() < total,
            folders,
        })
    }
}

/// The rules that AIRK made for the size of the index, the largest folder
/// first. Equal ones follow the order of the policy.
pub fn largest_first<'a>(rules: impl IntoIterator<Item = &'a DenyRule>) -> Vec<&'a DenyRule> {
    let mut rules: Vec<_> = rules
        .into_iter()
        .filter(|rule| rule.size.is_some())
        .collect();
    rules.sort_by_key(|rule| Reverse(rule.size.map(|size| (size.source_bytes, size.files))));
    rules
}

/// What a worker measured after its scan failed because the index was over a
/// size limit: the folders without which it fits, and the state that the scan
/// ran with. The service leaves them out only while that state is the present
/// one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OversizedIndex {
    pub job: Sha256Digest,
    pub source_revision: CatalogRevision,
    /// The digest of the exclusions, if the index has any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<Sha256Digest>,
    /// Generated files are left out from now on, which this index only
    /// suggested. `folders` can then be empty.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub generated_files: bool,
    pub folders: Vec<OversizedFolder>,
}

impl OversizedIndex {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (self.generated_files || !self.folders.is_empty())
                && self.folders.len() <= MAX_OVERSIZED_FOLDERS,
            "invalid number of oversized folders"
        );
        self.folders.iter().try_for_each(|folder| {
            validate_root_path(&folder.source)?;
            relative_path(&folder.path, false)?;
            folder.size.validate()
        })
    }
}

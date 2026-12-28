// SPDX-License-Identifier: Apache-2.0
//! Which folder an exclusion means, beside its saved path (Decision 210).
//!
//! The list is private to the service. It lies beside the source policy in
//! the saved policy and is no part of a digest, a
//! reply or a log. It says what must stay out, never what may be read.
use crate::{
    index_catalog::{DenyId, PathScope, encoded_size, relative_path},
    source_policy::{DenyReason, DenyRule, SourcePolicy},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const MAX_FOLDERS_PER_EXCLUSION: usize = 4;
/// Of the whole list, encoded.
pub const MAX_REMEMBERED_BYTES: usize = 128 * 1024;

/// The number that the file system gives a folder, and when it was created.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderNumber {
    /// The high and the low half of a 128-bit number.
    file: [u64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_unix_ns: Option<i64>,
}

impl FolderNumber {
    pub fn new(file: u128, created_unix_ns: Option<i64>) -> Self {
        Self {
            file: [(file >> 64) as u64, file as u64],
            created_unix_ns,
        }
    }
    pub fn file(&self) -> u128 {
        (u128::from(self.file[0]) << 64) | u128::from(self.file[1])
    }
}

/// Where the last scan that looked for a folder met it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FolderPlace {
    /// At the path of its exclusion.
    #[default]
    AtPath,
    /// Elsewhere in its source folder. The path is left out if the list would
    /// become too large, or if it cannot be written as a source path.
    Moved(Option<String>),
    /// A scan of the whole index met it nowhere.
    Gone,
}

impl FolderPlace {
    fn at_path(&self) -> bool {
        *self == Self::AtPath
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RememberedFolder {
    pub rule_id: DenyId,
    /// The volume of both folders on Windows. Other systems can number a device
    /// anew when they start, so there the folder is compared with its source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u64>,
    /// The source folder in which the folder was remembered.
    pub source: FolderNumber,
    pub folder: FolderNumber,
    #[serde(default, skip_serializing_if = "FolderPlace::at_path")]
    pub place: FolderPlace,
}

impl RememberedFolder {
    /// Both name the same folder for the same exclusion, wherever it lies.
    pub fn same_folder(&self, other: &Self) -> bool {
        (self.rule_id, self.volume, self.source, self.folder)
            == (other.rule_id, other.volume, other.source, other.folder)
    }
}

/// Whether an exclusion follows its folder: one folder below a source folder
/// that the user excluded. Single files and exclusions for size do not.
pub fn follows(rule: &DenyRule) -> bool {
    rule.kind == PathScope::Subtree && rule.reason == DenyReason::Trim && !rule.path.is_empty()
}

pub fn validate(list: &[RememberedFolder], policy: &SourcePolicy) -> Result<()> {
    encoded_size(&list, MAX_REMEMBERED_BYTES)?;
    for (at, entry) in list.iter().enumerate() {
        ensure!(
            policy
                .denies
                .iter()
                .any(|rule| rule.rule_id == entry.rule_id && follows(rule)),
            "a remembered folder has no exclusion"
        );
        let earlier = &list[..at];
        ensure!(
            earlier
                .iter()
                .filter(|other| other.rule_id == entry.rule_id)
                .count()
                < MAX_FOLDERS_PER_EXCLUSION
                && !earlier.iter().any(|other| other.same_folder(entry)),
            "an exclusion remembers too many folders"
        );
        if let FolderPlace::Moved(Some(path)) = &entry.place {
            relative_path(path, false)?;
        }
    }
    Ok(())
}

/// What stays remembered after a change of the exclusions. A removed exclusion
/// takes its folders with it, and excluding the folder again starts anew.
pub fn carried(list: &[RememberedFolder], policy: &SourcePolicy) -> Vec<RememberedFolder> {
    let stays = |entry: &&RememberedFolder| {
        policy
            .denies
            .iter()
            .any(|rule| rule.rule_id == entry.rule_id && follows(rule))
    };
    list.iter().filter(stays).cloned().collect()
}

/// The same for an index that moved to a new storage folder: its exclusions have
/// new IDs there, and name the same paths in the same source folders.
pub fn carried_over(
    list: &[RememberedFolder],
    before: &SourcePolicy,
    after: &SourcePolicy,
) -> Vec<RememberedFolder> {
    let place = |policy: &SourcePolicy, rule: &DenyRule| {
        policy
            .roots
            .iter()
            .find(|root| root.id == rule.source_root_id)
            .map(|root| (root.canonical_path.clone(), rule.path.clone()))
    };
    list.iter()
        .filter_map(|entry| {
            let old = before
                .denies
                .iter()
                .find(|rule| rule.rule_id == entry.rule_id)?;
            let named = place(before, old)?;
            let new = after
                .denies
                .iter()
                .find(|rule| follows(rule) && place(after, rule).as_ref() == Some(&named))?;
            Some(RememberedFolder {
                rule_id: new.rule_id,
                ..entry.clone()
            })
        })
        .collect()
}

/// Remember one more folder. `false` means that the list is full: the exclusion
/// then covers this folder by its path only, which the owner is told. A folder
/// that no scan met any more gives way first, one that still exists never does.
#[must_use]
pub fn remember(list: &mut Vec<RememberedFolder>, entry: RememberedFolder) -> bool {
    if list.iter().any(|other| other.same_folder(&entry)) {
        return true;
    }
    let mut next = list.clone();
    let of_rule = |list: &[RememberedFolder]| {
        list.iter()
            .filter(|other| other.rule_id == entry.rule_id)
            .count()
    };
    if of_rule(&next) >= MAX_FOLDERS_PER_EXCLUSION {
        let Some(gone) = next
            .iter()
            .position(|other| other.rule_id == entry.rule_id && other.place == FolderPlace::Gone)
        else {
            return false;
        };
        next.remove(gone);
    }
    next.push(entry);
    if !fit(&mut next) {
        return false;
    }
    *list = next;
    true
}

/// Keep the list within its size by leaving out last found paths, the newest
/// first. The folders stay excluded; only the note cannot name their new path.
#[must_use]
pub fn fit(list: &mut [RememberedFolder]) -> bool {
    loop {
        if encoded_size(&list, MAX_REMEMBERED_BYTES).is_ok() {
            return true;
        }
        let Some(entry) = list
            .iter_mut()
            .rev()
            .find(|entry| matches!(entry.place, FolderPlace::Moved(Some(_))))
        else {
            return false;
        };
        entry.place = FolderPlace::Moved(None);
    }
}

#[cfg(test)]
mod tests;

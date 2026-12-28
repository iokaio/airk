// SPDX-License-Identifier: Apache-2.0
//! The folders that exclusions remember, between the private record of the
//! service and the reads and scans of an index (Decision 210).
use crate::Kernel;
use airk_core::{
    identity::Sha256Digest,
    remembered_folders::{RememberedFolder, follows},
    source_policy::SourcePolicy,
};
pub use airk_ingest::remembered_folders::{ExcludedFolderMet, RememberedFolders};
use airk_ingest::remembered_folders::{FolderIdentity, Followed, Remembered};

use airk_store::service::registry::catalog::remembered::{FoldersMet, entry, identity_of, number};
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

/// Saves a folder that a scan met for the first time, and returns the list as it
/// is saved then. `None` means that the list has no room for it.
pub type SaveFolder =
    Box<dyn Fn(&RememberedFolder) -> Result<Option<Vec<RememberedFolder>>> + Send + Sync>;

fn rules(policy: &SourcePolicy) -> Vec<Followed> {
    policy
        .denies
        .iter()
        .filter(|rule| follows(rule))
        .filter_map(|rule| {
            let root = policy
                .roots
                .iter()
                .find(|root| root.id == rule.source_root_id)?;
            Some(Followed {
                rule_id: rule.rule_id,
                source: PathBuf::from(&root.canonical_path),
                path: rule.path.clone(),
            })
        })
        .collect()
}

/// The saved numbers as folders on the device where their source folder is now.
/// An entry of an exclusion that `rules` does not have counts for nothing.
fn folders(rules: &[Followed], saved: &[RememberedFolder]) -> Result<Vec<Remembered>> {
    let mut known = Vec::new();
    for saved in saved {
        let Some(rule) = rules.iter().find(|rule| rule.rule_id == saved.rule_id) else {
            continue;
        };
        let device = match saved.volume {
            Some(volume) => volume,
            None => {
                FolderIdentity::of(&rule.source)?
                    .context("the source folder has no identity")?
                    .volume
            }
        };
        known.push(Remembered {
            rule_id: saved.rule_id,
            source: rule.source.clone(),
            folder: identity_of(saved, &saved.folder, device),
        });
    }
    Ok(known)
}

/// For reads, which add nothing to the list. If it cannot be told which folders
/// these are, every read below a source folder is refused.
pub fn known(policy: Option<&SourcePolicy>, saved: &[RememberedFolder]) -> RememberedFolders {
    let rules = policy.map(rules).unwrap_or_default();
    match folders(&rules, saved) {
        Ok(known) => RememberedFolders::known(rules, known),
        Err(_) => RememberedFolders::unknown(),
    }
}

/// The remembered folders of one scan, and where it met them.
pub struct ScanMemory {
    policy: Sha256Digest,
    list: Arc<Mutex<Vec<RememberedFolder>>>,
    folders: RememberedFolders,
}

impl ScanMemory {
    pub fn new(
        policy: &SourcePolicy,
        saved: Vec<RememberedFolder>,
        save: SaveFolder,
    ) -> Result<Self> {
        let rules = rules(policy);
        let known = folders(&rules, &saved)?;
        let list = Arc::new(Mutex::new(saved));
        let sources: Vec<_> = rules
            .iter()
            .map(|rule| (rule.rule_id, rule.source.clone()))
            .collect();
        let newest = list.clone();
        let save = move |rule_id, folder: FolderIdentity| {
            let (_, source) = sources
                .iter()
                .find(|(id, _)| *id == rule_id)
                .context("a new folder has no exclusion")?;
            let source = FolderIdentity::of(Path::new(source))?
                .context("the source folder has no identity")?;
            let Some(saved) = save(&entry(rule_id, &source, &folder))? else {
                return Ok(false);
            };
            *newest.lock().unwrap_or_else(PoisonError::into_inner) = saved;
            Ok(true)
        };
        Ok(Self {
            policy: policy.identity()?,
            list,
            folders: RememberedFolders::new(rules, known, Box::new(save)),
        })
    }

    pub fn folders(&self) -> &RememberedFolders {
        &self.folders
    }

    /// What the scan can say about the saved list.
    pub fn met(&self) -> FoldersMet {
        let list = self
            .list
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let places = self.folders.places();
        let of = |saved: &RememberedFolder| {
            places
                .iter()
                .find(|met| met.rule_id == saved.rule_id && number(&met.folder) == saved.folder)
                .and_then(|met| met.path.clone())
        };
        FoldersMet {
            policy: Some(self.policy),
            places: list.iter().map(of).collect(),
            list,
            complete: self.folders.looked_everywhere(),
        }
    }
}

impl Kernel {
    /// What the next scan leaves out, read and saved by its owner just now. `None`
    /// if this index has no exclusions.
    pub fn remember_for_scan(
        &self,
        policy: Option<Sha256Digest>,
        saved: Vec<RememberedFolder>,
        save: SaveFolder,
    ) -> Result<Option<ScanMemory>> {
        let present = self.source_policy_for_work()?;
        let digest = present
            .as_ref()
            .map(|policy| policy.identity())
            .transpose()?;
        ensure!(
            policy == digest,
            "the exclusions of this index changed before its scan"
        );
        let Some(present) = present else {
            self.set_remembered_folders(RememberedFolders::none());
            return Ok(None);
        };
        let memory = ScanMemory::new(&present, saved, save)?;
        self.set_remembered_folders(memory.folders().clone());
        Ok(Some(memory))
    }

    /// Its owner sets them when it starts, and before every scan. Reads and scans
    /// then leave these folders out wherever they lie.
    pub fn set_remembered_folders(&self, folders: RememberedFolders) {
        // A lock that a panic left keeps refusing all work of this index.
        if let Ok(mut runtime) = self.source_policy.lock() {
            runtime.remembered = folders;
        }
    }

    pub fn remembered_folders(&self) -> RememberedFolders {
        match self.source_policy.lock() {
            Ok(runtime) => runtime.remembered.clone(),
            Err(_) => RememberedFolders::unknown(),
        }
    }
}

#[cfg(test)]
mod tests;

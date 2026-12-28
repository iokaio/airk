// SPDX-License-Identifier: Apache-2.0
//! Which folder an exclusion named when its owner reviewed it (Decision 210).
//!
//! It is kept in memory only, for each review by itself. A change is accepted if
//! the same folder still lies at the path, or still none does. Without what the
//! review saw, for example after a restart, the owner reviews it again: a folder
//! that lies there now can be another one than the reviewed one.
//!
//! A setup saves what its review saw with the reservation of the new index
//! (Decision 210), so an interrupted one can go on without another look.
use airk_core::{
    catalog_management::{CatalogOperation, CatalogRequest},
    catalog_setup::{
        IndexSetupRequest, SetupStage, UntrackedSetupFolder, setup_policy, setup_source_ids,
    },
    catalog_source_draft::FolderTracking,
    identity::Sha256Digest,
    index_catalog::DenyId,
    location_selection::Location,
    remembered_folders::follows,
    source_policy::{DenyRule, PolicyChange, SourcePolicy},
};
use airk_store::service::registry::{
    ServiceRegistry,
    catalog::remembered::{self, AtPath},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
};

/// Reviews that wait for their owner. The oldest gives way.
const OPEN_REVIEWS: usize = 256;
/// Reviews that gave way and are still known to be lost.
const LOST_REVIEWS: usize = 65_536;

/// What lay at the path of each exclusion that follows its folder.
pub type Seen = Vec<(DenyId, AtPath)>;

/// What a review tells its owner about the folders that the change excludes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FolderReview {
    /// The change excludes one folder.
    pub tracking: Option<FolderTracking>,
    /// The change excludes several folders. These are the ones that AIRK cannot
    /// follow, in the order of the change.
    pub untracked: Vec<Location>,
}

/// Another folder lies at the path than the review showed, or none any more.
#[derive(Debug)]
pub struct ExcludedFolderChanged;
impl ExcludedFolderChanged {
    pub const CODE: &'static str = "excluded_folder_changed";
}
impl std::fmt::Display for ExcludedFolderChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the excluded folder changed after its review")
    }
}
impl std::error::Error for ExcludedFolderChanged {}

/// This service does not know what the review saw.
#[derive(Debug)]
pub struct ReviewExpired;
impl ReviewExpired {
    pub const CODE: &'static str = "change_review_expired";
}
impl std::fmt::Display for ReviewExpired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the review of this change is no longer known")
    }
}
impl std::error::Error for ReviewExpired {}

/// One handle for every thread that answers a review or applies a change.
#[derive(Clone, Default)]
pub struct ReviewedFolders(Arc<Mutex<Reviews>>);

#[derive(Default)]
struct Reviews {
    open: VecDeque<(Sha256Digest, Seen)>,
    lost: VecDeque<Sha256Digest>,
    /// The source and the path of folders that a test puts on another drive.
    #[cfg(any(test, feature = "test-support"))]
    elsewhere: Vec<(String, String)>,
}

impl ReviewedFolders {
    /// Look at the folders that `request` excludes, and keep what lies there.
    pub fn review(&self, request: &CatalogRequest) -> Result<FolderReview> {
        let Some(seen) = self.look(request)? else {
            return Ok(FolderReview::default());
        };
        let tracking = match &seen[..] {
            [(_, AtPath::Folder(_))] => Some(FolderTracking::Tracked),
            [(_, AtPath::NotThere)] => Some(FolderTracking::NotThere),
            [(_, AtPath::NoCreationTime(_))] => Some(FolderTracking::NoCreationTime),
            _ => None,
        };
        let untracked = match tracking {
            Some(_) => Vec::new(),
            None => untracked(&request.operation, &seen),
        };
        self.keep(request.identity()?, seen)?;
        Ok(FolderReview {
            tracking,
            untracked,
        })
    }

    /// The same for a folder that is added with exclusions. It names those that
    /// AIRK cannot follow, in the order of the request.
    pub fn review_setup(&self, request: &IndexSetupRequest) -> Result<Vec<UntrackedSetupFolder>> {
        let Some((policy, seen)) = self.look_setup(request)? else {
            return Ok(Vec::new());
        };
        let untracked = policy
            .denies
            .iter()
            .filter(|rule| cannot_follow(&seen, rule.rule_id));
        let untracked = untracked
            .map(|rule| {
                let mut roots = policy.roots.iter();
                let source = roots
                    .find(|root| root.id == rule.source_root_id)
                    .context("an exclusion of a new index has no source folder")?;
                Ok(UntrackedSetupFolder {
                    source: source.canonical_path.clone(),
                    path: rule.path.clone(),
                })
            })
            .collect::<Result<_>>()?;
        self.keep(request.identity()?, seen)?;
        Ok(untracked)
    }

    /// What the review of `request` saw. Nothing is asked if the change excludes
    /// no folder.
    pub(crate) fn reviewed(&self, request: &CatalogRequest) -> Result<Option<Seen>> {
        if request.operation.followed_folders().is_none() {
            return Ok(None);
        }
        self.kept(request.identity()?).map(Some)
    }

    /// Refuse a setup whose excluded folders are not the reviewed ones.
    pub(crate) fn confirm_setup(&self, request: &IndexSetupRequest) -> Result<Seen> {
        let Some((_, now)) = self.look_setup(request)? else {
            return Ok(Seen::new());
        };
        let seen = self.kept(request.identity()?)?;
        ensure!(now == seen, ExcludedFolderChanged);
        Ok(seen)
    }

    fn kept(&self, request: Sha256Digest) -> Result<Seen> {
        let reviews = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = reviews.open.iter().find(|(of, _)| *of == request);
        Ok(kept.ok_or(ReviewExpired)?.1.clone())
    }

    /// The first review of a request stays, so a later one cannot make an earlier
    /// approval mean another folder. For the same reason a review that gave way
    /// is not made again under its request.
    fn keep(&self, request: Sha256Digest, seen: Seen) -> Result<()> {
        let mut reviews = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Reviews { open, lost, .. } = &mut *reviews;
        if let Some((_, first)) = open.iter().find(|(of, _)| *of == request) {
            ensure!(*first == seen, ExcludedFolderChanged);
            return Ok(());
        }
        ensure!(!lost.contains(&request), ReviewExpired);
        if open.len() >= OPEN_REVIEWS
            && let Some((oldest, _)) = open.pop_front()
        {
            if lost.len() >= LOST_REVIEWS {
                lost.pop_front();
            }
            lost.push_back(oldest);
        }
        open.push_back((request, seen));
        Ok(())
    }

    /// What lies now at the paths that `request` excludes. `None` if it excludes
    /// no folder.
    pub(crate) fn look(&self, request: &CatalogRequest) -> Result<Option<Seen>> {
        let Some((policy, rules)) = request.operation.followed_folders() else {
            return Ok(None);
        };
        self.at_paths(policy, rules).map(Some)
    }

    /// The same for the first exclusions of a new index, with its policy.
    fn look_setup(&self, request: &IndexSetupRequest) -> Result<Option<(SourcePolicy, Seen)>> {
        let Some(policy) = followed(request)? else {
            return Ok(None);
        };
        let rules = policy.denies.iter().filter(|rule| follows(rule));
        let seen = self.at_paths(&policy, rules.collect())?;
        Ok(Some((policy, seen)))
    }

    fn at_paths(&self, policy: &SourcePolicy, rules: Vec<&DenyRule>) -> Result<Seen> {
        rules
            .into_iter()
            .map(|rule| {
                let found = remembered::at_path(policy, rule)?;
                #[cfg(any(test, feature = "test-support"))]
                let found = self.unless_elsewhere(policy, rule, found);
                Ok((rule.rule_id, found))
            })
            .collect()
    }

    /// From now on, every look finds the folder at `path` of `source` on a drive
    /// that gives AIRK nothing to know it by. No test can count on such a drive.
    #[cfg(any(test, feature = "test-support"))]
    pub fn put_elsewhere(&self, source: &str, path: &str) {
        let mut reviews = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        reviews.elsewhere.push((source.into(), path.into()));
    }

    #[cfg(any(test, feature = "test-support"))]
    fn unless_elsewhere(&self, policy: &SourcePolicy, rule: &DenyRule, found: AtPath) -> AtPath {
        let reviews = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let elsewhere = reviews.elsewhere.iter().any(|(source, path)| {
            let mut roots = policy.roots.iter();
            *path == rule.path
                && roots
                    .any(|root| root.id == rule.source_root_id && root.canonical_path == *source)
        });
        match found {
            AtPath::Folder(entry) if elsewhere => AtPath::NoCreationTime(entry.folder),
            found => found,
        }
    }

    /// Lose what the reviews saw, as a restart does.
    #[cfg(any(test, feature = "test-support"))]
    pub fn forget_all(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Reviews::default();
    }
}

/// Whether the look found a folder that AIRK cannot know again.
fn cannot_follow(seen: &Seen, rule: DenyId) -> bool {
    seen.iter()
        .any(|(of, found)| *of == rule && matches!(found, AtPath::NoCreationTime(_)))
}

/// The folders that AIRK cannot follow among those that a change puts in the place
/// of exclusions by size.
fn untracked(operation: &CatalogOperation, seen: &Seen) -> Vec<Location> {
    let CatalogOperation::ChangeIndexPolicy {
        id,
        change: PolicyChange::ReplaceSizeExclusions { added, .. },
        ..
    } = operation
    else {
        return Vec::new();
    };
    added
        .iter()
        .filter(|rule| cannot_follow(seen, rule.rule_id))
        .map(|rule| Location {
            index_id: *id,
            source_root_id: rule.selector.source_root_id,
            path: rule.selector.path.clone(),
        })
        .collect()
}

/// Before a setup is applied, hand its reservation what the review saw, or refuse
/// a setup without its review. A saved request is judged by its receipt, without
/// another look: what lies at the paths now can be other folders, and the source
/// folder may be out of reach.
pub fn confirm_setup(
    registry: &mut ServiceRegistry,
    reviews: Option<&ReviewedFolders>,
    request: &IndexSetupRequest,
) -> Result<()> {
    registry.see_new_folders(Seen::new());
    if let Some(saved) = registry.index_setup_receipt(request.caller, &request.key)? {
        // Another request under this key is refused when it is applied.
        let goes_on = saved.request == *request && saved.stage != SetupStage::Ready;
        ensure!(
            !goes_on
                || followed(request)?.is_none()
                || registry.index_setup_reviewed(request.caller, &request.key)?,
            ReviewExpired
        );
        return Ok(());
    }
    let seen = match reviews {
        Some(reviews) => reviews.confirm_setup(request)?,
        None => {
            ensure!(followed(request)?.is_none(), ReviewExpired);
            Seen::new()
        }
    };
    registry.see_new_folders(seen);
    Ok(())
}

/// The exclusions of a new index, if one of them follows its folder. An index that
/// moves takes what it remembers along, so it needs no look.
fn followed(request: &IndexSetupRequest) -> Result<Option<SourcePolicy>> {
    if request.exclusions.is_empty() || request.moves.is_some() {
        return Ok(None);
    }
    let policy = setup_policy(request, &setup_source_ids(request)?, None)?;
    Ok(policy.filter(|policy| policy.denies.iter().any(follows)))
}

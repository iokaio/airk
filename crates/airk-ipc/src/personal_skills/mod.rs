// SPDX-License-Identifier: Apache-2.0
//! Installs, updates and removes the skills of this release in a client's
//! known personal folder. The only code that writes there; see the section
//! "Personal skills" in this crate's `CONTRACT.md`.
//!
//! The program that calls `apply` has already decided that its caller may
//! write. Reads and reviews create nothing.
mod locate;
mod lock;
mod plan;
mod profile;
mod records;
#[cfg(test)]
mod tests;
mod transaction;
mod tree;

pub use profile::Profile;

use airk_core::{
    personal_skills::{
        SkillApply, SkillCompare, SkillComparedFile, SkillComparison, SkillFileState, SkillFolder,
        SkillInventory, SkillOperation, SkillRefusal, SkillResult, SkillReview, SkillState,
    },
    skill_catalog::{SkillCatalog, SkillNameRefused, catalog},
};
use plan::{Scene, checks};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use tree::{Entry, package};

/// Whether an apply failed before any write could begin or after that boundary.
#[derive(Debug)]
pub enum ApplyFailure {
    Refused(SkillRefusal),
    AfterWrite(SkillRefusal),
}

impl From<SkillRefusal> for ApplyFailure {
    fn from(refusal: SkillRefusal) -> Self {
        Self::Refused(refusal)
    }
}

impl ApplyFailure {
    fn into_refusal(self) -> SkillRefusal {
        match self {
            Self::Refused(refusal) | Self::AfterWrite(refusal) => refusal,
        }
    }
}

/// One account's personal skill folders and AIRK's receipts for them.
#[derive(Clone, Debug)]
pub struct PersonalSkills<'a> {
    profile: Profile,
    /// This installation's private state folder.
    state: PathBuf,
    catalog: &'a SkillCatalog,
}

fn refused(code: &str, message: impl Into<String>) -> SkillRefusal {
    SkillRefusal::new(code, message)
}

/// Whether a text has the form of a skill name. It then is one plain folder
/// name on every platform.
fn is_name(text: &str) -> bool {
    !matches!(catalog().skill(text), Err(SkillNameRefused::Invalid))
}

/// More text than this does not help anyone to compare two skills.
const COMPARED_BYTES: usize = 1024 * 1024;

impl PersonalSkills<'static> {
    /// The skills of this release for `profile`. `state` is the private state
    /// folder of this installation.
    pub fn of_release(profile: Profile, state: PathBuf) -> Self {
        Self {
            profile,
            state,
            catalog: catalog(),
        }
    }
}

impl PersonalSkills<'_> {
    pub fn inventory(&self, folder: SkillFolder) -> Result<SkillInventory, SkillRefusal> {
        let scene = Scene::observe(self, folder)?;
        let skills: Vec<_> = scene
            .every_name()?
            .iter()
            .map(|name| scene.skill(name).row)
            // A receipt whose folder is gone, for a skill that this release
            // does not have.
            .filter(|row| row.state != SkillState::Missing || self.catalog.skill(&row.name).is_ok())
            .collect();
        let settled = scene.left.is_empty()
            && skills
                .iter()
                .all(|row| matches!(row.state, SkillState::Current | SkillState::Missing));
        Ok(SkillInventory {
            release: self.catalog.release.into(),
            destination: scene.destination(),
            skills,
            running: scene.running()?,
            checks: checks(settled),
            left_behind: scene.left,
        })
    }

    /// Computes the exact proposal. Writes and stores nothing.
    pub fn preview(
        &self,
        operation: &SkillOperation,
        now_unix_ms: u64,
    ) -> Result<SkillReview, SkillRefusal> {
        let scene = Scene::observe(self, operation.folder())?;
        scene.plan(operation)?.review(now_unix_ms)
    }

    /// Makes the reviewed change if it is still the same change.
    ///
    /// `permitted` is asked again directly before each missing folder that this
    /// creates and before the first visible change of each skill. If it says no
    /// before the first skill, no skill is changed. If it says no later, the
    /// skill at hand is finished and the rest stays `pending`. `now_unix_ms` is
    /// asked again after the preparation.
    pub fn apply(
        &self,
        request: &SkillApply,
        now_unix_ms: &dyn Fn() -> u64,
        permitted: &dyn Fn() -> bool,
    ) -> Result<SkillResult, SkillRefusal> {
        self.apply_with_outcome(request, now_unix_ms, permitted)
            .map_err(ApplyFailure::into_refusal)
    }

    /// Like [Self::apply], with the distinction between a refusal and a failed
    /// reply after filesystem writes may have begun.
    pub fn apply_with_outcome(
        &self,
        request: &SkillApply,
        now_unix_ms: &dyn Fn() -> u64,
        permitted: &dyn Fn() -> bool,
    ) -> Result<SkillResult, ApplyFailure> {
        transaction::apply(self, request, now_unix_ms, permitted)
    }

    /// The files of one skill, beside the files of this release.
    pub fn compare(&self, request: &SkillCompare) -> Result<SkillComparison, SkillRefusal> {
        let scene = Scene::observe(
            self,
            SkillFolder {
                client: request.client,
                shared: request.shared,
            },
        )?;
        scene.require_known(&request.name)?;
        let seen = scene.skill(&request.name);
        let released = self.catalog.skill(&request.name).ok();
        let expected = released.map_or_else(Vec::new, package);
        let nothing = BTreeMap::new();
        let (local, rows) = match &seen.entry {
            Entry::Folder(contents) => (&contents.files, contents.differences(&expected)),
            _ => (&nothing, Vec::new()),
        };
        let mut paths: BTreeSet<&str> = rows.iter().map(|row| row.path.as_str()).collect();
        // Any other entry cannot be compared.
        if matches!(seen.entry, Entry::Folder(_) | Entry::Missing) {
            paths.extend(expected.iter().map(|file| file.path.as_str()));
        }
        let mut left = COMPARED_BYTES;
        let files = paths
            .into_iter()
            .map(|path| {
                let mut omitted = false;
                let mut text = |bytes: &[u8]| {
                    let text = std::str::from_utf8(bytes).ok()?;
                    match left.checked_sub(text.len()) {
                        Some(rest) => left = rest,
                        None => omitted = true,
                    }
                    (!omitted).then(|| text.to_owned())
                };
                let mut files = released.iter().flat_map(|skill| &skill.files);
                let release_text = files
                    .find(|file| file.path == path)
                    .and_then(|file| text(file.text.as_bytes()));
                let local_text = local.get(path).and_then(|file| text(&file.bytes));
                SkillComparedFile {
                    path: path.into(),
                    release_text,
                    local_text,
                    omitted,
                    state: if seen.entry == Entry::Missing {
                        Some(SkillFileState::Missing)
                    } else {
                        rows.iter()
                            .find(|row| row.path == path)
                            .map(|row| row.state)
                    },
                }
            })
            .collect();
        Ok(SkillComparison {
            release: self.catalog.release.into(),
            destination: scene.destination(),
            skill: seen.row,
            files,
        })
    }
}

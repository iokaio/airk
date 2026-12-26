// SPDX-License-Identifier: Apache-2.0
//! Files that a program wrote by itself, such as logs, and that AIRK leaves out of
//! an index (Decision 201): the setting, the user's choices, and what the last
//! complete scan found. The rule itself is in `airk-ingest`.
use crate::{
    identity::{Sha256Digest, framed_digest},
    index_catalog::{SourceRootId, relative_path, unique_bounded},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::{cmp::Reverse, collections::BTreeMap};

/// The only rule so far. A changed rule gets a new number.
pub const RULE: u32 = 1;
/// The most places that the user can keep in one index.
pub const MAX_KEPT: usize = 64;
/// The most folders that one stored result names, and the length of all their
/// paths together.
pub const MAX_JUDGED_FOLDERS: usize = 1_024;
pub const MAX_JUDGED_PATH_BYTES: usize = 256 * 1024;

/// `generated-files.json` of an index: the rule is on unless the source policy
/// says something else. An index without the file only gets suggestions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedFilesDefault {
    schema: u32,
    rule: u32,
}

impl GeneratedFilesDefault {
    pub const FILE: &'static str = "generated-files.json";
    pub const ON: Self = Self {
        schema: 1,
        rule: RULE,
    };
    /// No valid file is longer.
    pub const MAX_BYTES: u64 = 256;

    pub fn read(bytes: &[u8]) -> Result<Self> {
        let value: Self =
            serde_json::from_slice(bytes).context("invalid setting for generated files")?;
        ensure!(
            value == Self::ON,
            "unsupported schema or rule in the setting for generated files"
        );
        Ok(value)
    }

    pub fn bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }
}

/// One place where the user keeps generated files in the index.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeptFolders {
    Folder(KeptFolder),
    Class(KeptClass),
}

/// One folder with everything in it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptFolder {
    pub root: SourceRootId,
    pub path: String,
}

/// Every folder `name` in a subfolder of `parent`, also a later one. An empty
/// `parent` is the source folder.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptClass {
    pub root: SourceRootId,
    pub parent: String,
    pub name: String,
}

/// `path` below `folder`, or the empty path for the folder itself. The empty
/// folder is the source folder.
fn below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    if folder.is_empty() {
        return Some(path);
    }
    let rest = path.strip_prefix(folder)?;
    if rest.is_empty() {
        return Some(rest);
    }
    rest.strip_prefix('/')
}

/// What the user can keep in a source folder that is named beside it: the same
/// two forms as [`KeptFolders`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FolderPlace {
    Folder(OneFolder),
    Class(FolderClass),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OneFolder {
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderClass {
    pub parent: String,
    pub name: String,
}

impl FolderPlace {
    pub fn folder(path: impl Into<String>) -> Self {
        Self::Folder(OneFolder { path: path.into() })
    }

    pub fn class(parent: impl Into<String>, name: impl Into<String>) -> Self {
        Self::Class(FolderClass {
            parent: parent.into(),
            name: name.into(),
        })
    }

    /// The class that a folder belongs to. A folder directly in the source folder
    /// has none.
    fn class_of(path: &str) -> Option<Self> {
        let (above, name) = path.rsplit_once('/')?;
        let parent = above.rsplit_once('/').map_or("", |(parent, _)| parent);
        Some(Self::class(parent, name))
    }

    pub fn in_root(self, root: SourceRootId) -> KeptFolders {
        match self {
            Self::Folder(OneFolder { path }) => KeptFolders::Folder(KeptFolder { root, path }),
            Self::Class(FolderClass { parent, name }) => {
                KeptFolders::Class(KeptClass { root, parent, name })
            }
        }
    }
}

/// Why AIRK refuses what the user chose about generated files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeneratedFilesRefused {
    /// More places than an index can hold, by their number or their length.
    TooManyPlaces,
    /// A place is not a folder that can be kept.
    InvalidPlace,
}

impl GeneratedFilesRefused {
    pub fn code(self) -> &'static str {
        match self {
            Self::TooManyPlaces => "generated_files_too_many_places",
            Self::InvalidPlace => "generated_files_place_invalid",
        }
    }
}

impl std::fmt::Display for GeneratedFilesRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for GeneratedFilesRefused {}

impl KeptFolders {
    pub fn place(&self) -> FolderPlace {
        match self {
            Self::Folder(kept) => FolderPlace::folder(&kept.path),
            Self::Class(kept) => FolderPlace::class(&kept.parent, &kept.name),
        }
    }

    pub fn root(&self) -> SourceRootId {
        match self {
            Self::Folder(kept) => kept.root,
            Self::Class(kept) => kept.root,
        }
    }

    fn validate(&self) -> Result<()> {
        match self {
            Self::Folder(kept) => relative_path(&kept.path, false),
            Self::Class(kept) => {
                relative_path(&kept.parent, true)?;
                relative_path(&kept.name, false)?;
                ensure!(!kept.name.contains('/'), "a class of folders has one name");
                Ok(())
            }
        }
    }

    /// Whether `path` is a kept folder, or lies in one.
    pub fn covers(&self, path: &str) -> bool {
        match self {
            Self::Folder(kept) => below(path, &kept.path).is_some(),
            Self::Class(kept) => below(path, &kept.parent)
                .and_then(|rest| rest.split('/').nth(1))
                .is_some_and(|name| name == kept.name),
        }
    }

    /// Whether the folder `path` is a kept one, lies in one, or can hold one.
    pub fn meets(&self, path: &str) -> bool {
        self.covers(path)
            || match self {
                Self::Folder(kept) => below(&kept.path, path).is_some(),
                Self::Class(kept) => {
                    below(&kept.parent, path).is_some()
                        || below(path, &kept.parent).is_some_and(|rest| !rest.contains('/'))
                }
            }
    }
}

/// The choices of the user in the source policy. They take the place of the
/// default of the index, also when the last kept folder is taken back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedFilesChoices {
    pub rule: u32,
    pub on: bool,
    /// In ascending order.
    pub kept: Vec<KeptFolders>,
}

impl GeneratedFilesChoices {
    /// What AIRK chooses by itself for an index over a size limit.
    pub fn turned_on() -> Self {
        Self {
            rule: RULE,
            on: true,
            kept: vec![],
        }
    }

    /// The choices of the user with their places in the order that is stored.
    pub fn new(on: bool, mut kept: Vec<KeptFolders>) -> Self {
        kept.sort();
        kept.dedup();
        Self {
            rule: RULE,
            on,
            kept,
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(self.rule == RULE, "unsupported rule for generated files");
        unique_bounded(&self.kept, MAX_KEPT)?;
        ensure!(self.kept.is_sorted(), "kept folders are out of order");
        self.kept.iter().try_for_each(KeptFolders::validate)
    }
}

/// Whether AIRK leaves generated files out of one index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedFilesState {
    On,
    /// The user turned the rule off.
    Off,
    /// The index was made by an earlier version, and nobody chose yet.
    Suggested,
}

/// The one answer to "on, off or only suggested, and what is kept".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedFilesSetting {
    pub state: GeneratedFilesState,
    pub kept: Vec<KeptFolders>,
}

impl GeneratedFilesSetting {
    /// `choices` are those of the source policy of the index.
    pub fn of(
        default: Option<GeneratedFilesDefault>,
        choices: Option<&GeneratedFilesChoices>,
    ) -> Self {
        match choices {
            Some(choices) => Self {
                state: if choices.on {
                    GeneratedFilesState::On
                } else {
                    GeneratedFilesState::Off
                },
                kept: choices.kept.clone(),
            },
            None => Self {
                state: match default {
                    Some(_) => GeneratedFilesState::On,
                    None => GeneratedFilesState::Suggested,
                },
                kept: vec![],
            },
        }
    }

    pub fn is_on(&self) -> bool {
        self.state == GeneratedFilesState::On
    }

    pub fn is_off(&self) -> bool {
        self.state == GeneratedFilesState::Off
    }

    /// The input of Decision 186: a different one makes the next check read
    /// every file. `None` while the rule is only suggested, so that an older
    /// index keeps its stored configuration.
    pub fn digest(&self) -> Result<Option<Sha256Digest>> {
        if self.state == GeneratedFilesState::Suggested {
            return Ok(None);
        }
        Ok(Some(framed_digest(
            b"airk/generated-files/1",
            &[
                &RULE.to_be_bytes(),
                &[u8::from(self.is_on())],
                &serde_json::to_vec(&self.kept)?,
            ],
        )))
    }
}

/// Why a folder or files in it are left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderReason {
    /// Nearly all files in it are generated. The others stay.
    GeneratedFiles,
    /// It holds the installed packages of a Python environment.
    PythonPackages,
}

/// A folder with what is left out of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JudgedFolder {
    pub path: String,
    pub reason: FolderReason,
    pub files: u64,
    pub source_bytes: u64,
}

/// What a complete scan left out of one source folder, or would leave out if
/// the user turned the rule on. It only reports: no scan reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JudgedFiles {
    pub rule: u32,
    /// The digest of the setting that the scan left the files out with. `None`
    /// for a suggestion, whose files are in the index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out_by: Option<Sha256Digest>,
    /// Of all folders, also of those that `folders` does not name.
    pub total_folders: u64,
    pub files: u64,
    pub source_bytes: u64,
    /// In the order of their paths. If not all fit, those with the most files.
    pub folders: Vec<JudgedFolder>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawJudgedFiles {
    rule: u32,
    #[serde(default)]
    left_out_by: Option<Sha256Digest>,
    total_folders: u64,
    files: u64,
    source_bytes: u64,
    folders: Vec<JudgedFolder>,
}

impl<'de> Deserialize<'de> for JudgedFiles {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawJudgedFiles::deserialize(deserializer)?;
        let value = Self {
            rule: raw.rule,
            left_out_by: raw.left_out_by,
            total_folders: raw.total_folders,
            files: raw.files,
            source_bytes: raw.source_bytes,
            folders: raw.folders,
        };
        value.validate().map_err(D::Error::custom)?;
        Ok(value)
    }
}

impl JudgedFiles {
    /// `None` if there is nothing to report.
    pub fn of(left_out_by: Option<Sha256Digest>, mut folders: Vec<JudgedFolder>) -> Option<Self> {
        let sum = |size: fn(&JudgedFolder) -> u64| folders.iter().map(size).sum::<u64>();
        let (files, source_bytes) = (
            sum(|folder| folder.files),
            sum(|folder| folder.source_bytes),
        );
        let total_folders = folders.len() as u64;
        // A name that no other list can carry either is only counted.
        folders.retain(|folder| relative_path(&folder.path, false).is_ok());
        folders.sort_by(|left, right| {
            (Reverse(left.files), &left.path).cmp(&(Reverse(right.files), &right.path))
        });
        let mut bytes = 0usize;
        let fitting = folders
            .iter()
            .take(MAX_JUDGED_FOLDERS)
            .take_while(|folder| {
                bytes = bytes.saturating_add(folder.path.len());
                bytes <= MAX_JUDGED_PATH_BYTES
            })
            .count();
        folders.truncate(fitting);
        folders.sort_by(|left, right| left.path.cmp(&right.path));
        (total_folders > 0).then_some(Self {
            rule: RULE,
            left_out_by,
            total_folders,
            files,
            source_bytes,
            folders,
        })
    }

    pub fn is_truncated(&self) -> bool {
        (self.folders.len() as u64) < self.total_folders
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.rule == RULE, "unsupported rule for generated files");
        ensure!(
            self.total_folders > 0
                && self.folders.len() <= MAX_JUDGED_FOLDERS
                && self.folders.len() as u64 <= self.total_folders
                && self
                    .folders
                    .iter()
                    .map(|folder| folder.path.len())
                    .sum::<usize>()
                    <= MAX_JUDGED_PATH_BYTES,
            "invalid number of judged folders"
        );
        ensure!(
            self.folders
                .windows(2)
                .all(|pair| pair[0].path < pair[1].path),
            "judged folders are out of order"
        );
        let (mut files, mut bytes) = (0u64, 0u64);
        for folder in &self.folders {
            relative_path(&folder.path, false)?;
            ensure!(folder.files > 0, "a judged folder without files");
            files = files.saturating_add(folder.files);
            bytes = bytes.saturating_add(folder.source_bytes);
        }
        ensure!(
            if self.is_truncated() {
                files <= self.files && bytes <= self.source_bytes
            } else {
                files == self.files && bytes == self.source_bytes
            },
            "the totals of the judged folders do not add up"
        );
        Ok(())
    }
}

/// The most places that a status names, and the length of their paths together.
pub const MAX_JUDGED_PLACES: usize = 16;
pub const MAX_JUDGED_PLACE_BYTES: usize = 4_096;

/// What one index does with generated files, for a reader of the whole index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedFilesStatus {
    pub rule: u32,
    /// The present setting.
    pub state: GeneratedFilesState,
    /// The places that the user keeps. A policy has at most [`MAX_KEPT`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<KeptPlace>,
    /// The last complete scan ran with another setting, other exclusions or
    /// other source folders. Nothing is said about files until the next one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending: bool,
    /// These files are not in the index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<JudgedSummary>,
    /// These files are in the index. They would be left out if the user turned
    /// the rule on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested: Option<JudgedSummary>,
}

/// The files of all source folders, with the places that they are in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JudgedSummary {
    pub files: u64,
    pub source_bytes: u64,
    pub total_folders: u64,
    /// Most files first.
    pub places: Vec<JudgedPlace>,
    /// `places` does not name every folder, so the numbers of a place can be too
    /// low. The totals are complete.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

/// One folder, or the folders of one name in the subfolders of one folder. The
/// user keeps them as they stand here, in one place of the policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JudgedPlace {
    pub root: SourceRootId,
    /// The alias of an additional source folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    pub place: FolderPlace,
    pub folders: u64,
    /// The one of the folder with the most files.
    pub reason: FolderReason,
    pub files: u64,
    pub source_bytes: u64,
}

/// One place that the user keeps, as [`JudgedPlace`] spells it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptPlace {
    pub root: SourceRootId,
    /// The alias of an additional source folder. Also absent if the index does
    /// not have the source folder any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    pub place: FolderPlace,
}

/// A source folder as a summary names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JudgedRoot<'a> {
    pub id: SourceRootId,
    /// Empty for the primary one.
    pub alias: &'a str,
}

impl JudgedRoot<'_> {
    fn shown_alias(&self) -> Option<String> {
        (!self.alias.is_empty()).then(|| self.alias.to_owned())
    }
}

impl GeneratedFilesStatus {
    /// `judged` is what the last complete scan stored for each of `roots`, or what
    /// a measurement found in it. `None` if it does not belong to `setting`, or if
    /// the exclusions or source folders changed since. A status that has nothing
    /// to say, as for an index that no such scan has seen yet, is `None`.
    pub fn of(
        setting: &GeneratedFilesSetting,
        roots: &[JudgedRoot<'_>],
        judged: Option<&[(JudgedRoot<'_>, &JudgedFiles)]>,
    ) -> Result<Option<Self>> {
        let left_out_by = setting.is_on().then(|| setting.digest()).transpose()?;
        let left_out_by = left_out_by.flatten();
        let judged = judged.filter(|judged| {
            judged
                .iter()
                .all(|(_, judged)| judged.left_out_by == left_out_by)
        });
        let summary = judged.and_then(JudgedSummary::of);
        let (left_out, suggested) = match setting.state {
            GeneratedFilesState::On => (summary, None),
            // The user has decided, so AIRK suggests nothing.
            GeneratedFilesState::Off => (None, None),
            GeneratedFilesState::Suggested if judged.is_some() && summary.is_none() => {
                return Ok(None);
            }
            GeneratedFilesState::Suggested => (None, summary),
        };
        Ok(Some(Self {
            rule: RULE,
            state: setting.state,
            kept: setting
                .kept
                .iter()
                .map(|kept| KeptPlace {
                    root: kept.root(),
                    alias: roots
                        .iter()
                        .find(|root| root.id == kept.root())
                        .and_then(JudgedRoot::shown_alias),
                    place: kept.place(),
                })
                .collect(),
            pending: judged.is_none(),
            left_out,
            suggested,
        }))
    }
}

impl JudgedSummary {
    fn of(judged: &[(JudgedRoot<'_>, &JudgedFiles)]) -> Option<Self> {
        let sum = |size: fn(&JudgedFiles) -> u64| {
            judged
                .iter()
                .fold(0u64, |sum, (_, judged)| sum.saturating_add(size(judged)))
        };
        let total_folders = sum(|judged| judged.total_folders);
        let mut places = judged
            .iter()
            .flat_map(|(root, judged)| places_of(*root, &judged.folders))
            .collect::<Vec<_>>();
        places.sort_by(|left, right| {
            let order = |place: &JudgedPlace| (Reverse(place.files), place.place.clone());
            order(left).cmp(&order(right))
        });
        places.truncate(MAX_JUDGED_PLACES);
        let mut bytes = 0usize;
        places.retain(|place| {
            let next = bytes.saturating_add(match &place.place {
                FolderPlace::Folder(folder) => folder.path.len(),
                FolderPlace::Class(class) => class.parent.len() + class.name.len(),
            });
            let fits = next <= MAX_JUDGED_PLACE_BYTES;
            if fits {
                bytes = next;
            }
            fits
        });
        let named = places.iter().map(|place| place.folders).sum::<u64>();
        (total_folders > 0).then_some(Self {
            files: sum(|judged| judged.files),
            source_bytes: sum(|judged| judged.source_bytes),
            total_folders,
            truncated: named < total_folders,
            places,
        })
    }
}

/// The folders of one source folder. A folder that is alone in its class stands
/// for itself.
fn places_of(root: JudgedRoot<'_>, folders: &[JudgedFolder]) -> Vec<JudgedPlace> {
    let mut classes = BTreeMap::<FolderPlace, Vec<&JudgedFolder>>::new();
    for folder in folders {
        let class = FolderPlace::class_of(&folder.path);
        let place = class.unwrap_or_else(|| FolderPlace::folder(&folder.path));
        classes.entry(place).or_default().push(folder);
    }
    let place = |(class, folders): (FolderPlace, Vec<&JudgedFolder>)| {
        let sum = |size: fn(&JudgedFolder) -> u64| {
            folders
                .iter()
                .fold(0u64, |sum, folder| sum.saturating_add(size(folder)))
        };
        let largest = folders.iter().max_by_key(|folder| folder.files)?;
        Some(JudgedPlace {
            root: root.id,
            alias: root.shown_alias(),
            place: match folders.as_slice() {
                [only] => FolderPlace::folder(&only.path),
                _ => class,
            },
            folders: folders.len() as u64,
            reason: largest.reason,
            files: sum(|folder| folder.files),
            source_bytes: sum(|folder| folder.source_bytes),
        })
    };
    classes.into_iter().filter_map(place).collect()
}

#[cfg(test)]
mod tests;

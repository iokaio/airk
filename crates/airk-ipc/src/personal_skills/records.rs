// SPDX-License-Identifier: Apache-2.0
//! AIRK's receipts and the list of its staging folders, in the private state
//! folder. One set for each personal folder, whoever reads that folder.
use super::{
    is_name,
    tree::{Contents, FileRecord, digest, package},
};
use crate::{endpoint, private_record};
use airk_core::skill_catalog::SkillCatalog;
use airk_process::directory::{OpenedDirectory, validate_child_name};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeSet, ffi::OsStr, io, path::Path};

const FOLDER: &str = "personal-skills";
const RECEIPT_SCHEMA: &str = "airk.skill-receipt/1";
const LEFT_SCHEMA: &str = "airk.skill-leftovers/1";
// No skill name can have an underscore.
const LEFT: &str = "_left.json";
const LIMIT: usize = 256 * 1024;
const MAX_RECORDS: usize = 512;

/// One copy that AIRK put in place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Installed {
    pub release: String,
    /// The folder object itself, so a folder that later takes the name does
    /// not count as AIRK's.
    pub directory: String,
    pub files: Vec<FileRecord>,
}

/// Some files, each one below the skill's folder and named once.
fn are_package_files(files: &[FileRecord]) -> bool {
    let distinct: BTreeSet<_> = files.iter().map(|file| &file.path).collect();
    !files.is_empty()
        && distinct.len() == files.len()
        && files.iter().all(|file| {
            file.path
                .split('/')
                .all(|part| validate_child_name(OsStr::new(part)).is_ok())
        })
}

impl Installed {
    fn valid(&self) -> bool {
        !self.directory.is_empty() && are_package_files(&self.files)
    }

    /// A copy of a released skill.
    pub fn of_release(catalog: &SkillCatalog, name: &str, copy: &Contents) -> Result<Self> {
        Ok(Self {
            release: catalog.release.into(),
            directory: copy.id.clone(),
            files: package(catalog.skill(name)?),
        })
    }

    pub fn unchanged(&self, contents: &Contents) -> bool {
        self.directory == contents.id && contents.equals(&self.files)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    schema: String,
    folder: String,
    name: String,
    pub installed: Installed,
    /// The copy that an update replaces. It leaves the receipt when the update
    /// ends, so it also shows that an update stopped.
    pub previous: Option<Installed>,
}

impl Receipt {
    pub fn new(
        folder: &str,
        name: &str,
        installed: Installed,
        previous: Option<Installed>,
    ) -> Self {
        Self {
            schema: RECEIPT_SCHEMA.into(),
            folder: folder.into(),
            name: name.into(),
            installed,
            previous,
        }
    }

    /// The recorded copy with this folder object.
    pub fn of(&self, contents: &Contents) -> Option<&Installed> {
        std::iter::once(&self.installed)
            .chain(&self.previous)
            .find(|copy| copy.directory == contents.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Proof {
    None,
    Unreadable,
    Receipt(Box<Receipt>),
}

const STAGE_PREFIX: &str = ".airk-skills-";

/// A new name for a staging folder.
pub(super) fn new_stage_name() -> Result<String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(format!(
        "{STAGE_PREFIX}{:032x}",
        u128::from_be_bytes(random)
    ))
}

/// The staging folders that may still stand. A path is on this list before its
/// folder exists, and leaves it after the folder is gone.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Left {
    schema: String,
    folder: String,
    paths: Vec<String>,
}

/// Whether a name has the form of [`new_stage_name`].
pub(super) fn is_stage_name(name: &OsStr) -> bool {
    let random = name
        .to_str()
        .and_then(|name| name.strip_prefix(STAGE_PREFIX));
    random.is_some_and(|random| {
        let hexadecimal = |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        random.len() == 32 && random.bytes().all(hexadecimal)
    })
}

/// Whether AIRK can have put a staging folder there for `folder`: directly
/// below one of the directories that lead to it.
fn is_stage_of(folder: &str, path: &str) -> bool {
    let path = Path::new(path);
    path.file_name().is_some_and(is_stage_name)
        && path.parent().is_some_and(|parent| {
            parent.is_absolute() && Path::new(folder).ancestors().skip(1).any(|a| a == parent)
        })
}

/// The records of one personal folder.
pub(super) struct Records {
    /// Absent until AIRK first changes this folder.
    dir: Option<OpenedDirectory>,
    folder: String,
}

impl Records {
    /// Reads only. Creates nothing.
    pub fn open(state: &Path, folder: &str) -> Result<Self> {
        let state = match OpenedDirectory::open(state) {
            Ok(state) => private(state)?,
            // A portable copy that never started has no state yet.
            Err(error) => absent(error)?,
        };
        let all = state.map_or(Ok(None), |state| child(&state, FOLDER))?;
        let dir = all.map_or(Ok(None), |all| child(&all, &folder_key(folder)))?;
        Ok(Self {
            dir,
            folder: folder.into(),
        })
    }

    /// Makes room for the folder's records.
    pub fn prepare(state: &Path, folder: &str) -> Result<()> {
        endpoint::prepare_root(state)?;
        let all = child_or_new(&OpenedDirectory::open(state)?, FOLDER)?;
        child_or_new(&all, &folder_key(folder))?;
        Ok(())
    }

    fn dir(&self) -> Result<&OpenedDirectory> {
        self.dir.as_ref().context("skill records are not open")
    }

    pub fn proof(&self, name: &str) -> Proof {
        let Some(dir) = &self.dir else {
            return Proof::None;
        };
        match read::<Receipt>(dir, &file_name(name)) {
            Ok(None) => Proof::None,
            Ok(Some(receipt))
                if receipt.schema == RECEIPT_SCHEMA
                    && receipt.folder == self.folder
                    && receipt.name == name
                    && receipt.installed.valid()
                    && receipt.previous.as_ref().is_none_or(Installed::valid) =>
            {
                Proof::Receipt(Box::new(receipt))
            }
            _ => Proof::Unreadable,
        }
    }

    /// The names with a receipt, in order.
    pub fn names(&self) -> Result<Vec<String>> {
        let Some(dir) = &self.dir else {
            return Ok(Vec::new());
        };
        let mut names: Vec<_> = dir
            .entry_names(MAX_RECORDS)?
            .iter()
            .filter_map(|name| name.to_str()?.strip_suffix(".json"))
            .filter(|name| is_name(name))
            .map(str::to_owned)
            .collect();
        names.sort();
        Ok(names)
    }

    pub fn write(&self, receipt: &Receipt) -> Result<()> {
        write(self.dir()?, &file_name(&receipt.name), receipt)
    }

    pub fn forget(&self, name: &str) -> Result<()> {
        remove(self.dir()?, &file_name(name))
    }

    /// The listed paths where something still stands. A list with any other
    /// path is damaged, and none of its paths is looked at.
    pub fn left(&self) -> Result<Vec<String>> {
        let Some(dir) = &self.dir else {
            return Ok(Vec::new());
        };
        let Some(left) = read::<Left>(dir, LEFT)? else {
            return Ok(Vec::new());
        };
        ensure!(
            left.schema == LEFT_SCHEMA
                && left.folder == self.folder
                && left
                    .paths
                    .iter()
                    .all(|path| is_stage_of(&self.folder, path)),
            "the list of leftovers, {LEFT}, is damaged. AIRK did not look at its paths"
        );
        let mut paths = left.paths;
        paths.retain(|path| still_stands(Path::new(path)));
        Ok(paths)
    }

    pub fn write_left(&self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return remove(self.dir()?, LEFT);
        }
        let left = Left {
            schema: LEFT_SCHEMA.into(),
            folder: self.folder.clone(),
            paths: paths.to_vec(),
        };
        write(self.dir()?, LEFT, &left)
    }
}

/// `false` only when the path certainly leads to nothing.
fn still_stands(path: &Path) -> bool {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return true;
    };
    let gone = |error: io::Error| error.kind() == io::ErrorKind::NotFound;
    match OpenedDirectory::open(parent) {
        Ok(parent) => !parent.entry_kind(name).is_err_and(gone),
        Err(error) => !gone(error),
    }
}

fn folder_key(folder: &str) -> String {
    digest(folder.as_bytes()).to_string()
}

fn file_name(name: &str) -> String {
    format!("{name}.json")
}

fn private(dir: OpenedDirectory) -> Result<Option<OpenedDirectory>> {
    endpoint::require_private_directory_handle(dir.as_file())?;
    Ok(Some(dir))
}

fn absent(error: io::Error) -> Result<Option<OpenedDirectory>> {
    if error.kind() == io::ErrorKind::NotFound {
        Ok(None)
    } else {
        Err(error.into())
    }
}

fn child(parent: &OpenedDirectory, name: &str) -> Result<Option<OpenedDirectory>> {
    match parent.open_child(OsStr::new(name)) {
        Ok(dir) => private(dir),
        Err(error) => absent(error),
    }
}

fn child_or_new(parent: &OpenedDirectory, name: &str) -> Result<OpenedDirectory> {
    if let Some(dir) = child(parent, name)? {
        return Ok(dir);
    }
    match endpoint::create_root_at(parent, OsStr::new(name)) {
        Ok(dir) => Ok(dir),
        // Another program may have created it first.
        Err(error) => child(parent, name)?.ok_or(error),
    }
}

fn read<T: DeserializeOwned>(dir: &OpenedDirectory, name: &str) -> Result<Option<T>> {
    private_record::read_private_at(dir, name, LIMIT)?
        .map(|bytes| serde_json::from_slice(&bytes).context("a skill record cannot be read"))
        .transpose()
}

fn write(dir: &OpenedDirectory, name: &str, value: &impl Serialize) -> Result<()> {
    private_record::write_private_at(dir, name, &serde_json::to_vec(value)?, LIMIT, true)
}

fn remove(dir: &OpenedDirectory, name: &str) -> Result<()> {
    if let Some(bytes) = private_record::read_private_at(dir, name, LIMIT)? {
        private_record::remove_private_at(dir, name, &bytes)?;
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn folders_that_differ_only_in_case_have_their_own_records() {
    let state = crate::test_support::PrivateTempDir::new().unwrap();
    let (upper, lower) = ("C:\\Work\\skills", "C:\\work\\skills");
    for folder in [upper, lower] {
        Records::prepare(state.path(), folder).unwrap();
    }
    let stage = format!("C:\\Work\\{}", new_stage_name().unwrap());
    let records = Records::open(state.path(), upper).unwrap();
    write(records.dir().unwrap(), "airk-alpha.json", &"not a receipt").unwrap();
    records.write_left(&[stage]).unwrap();
    assert_eq!(records.proof("airk-alpha"), Proof::Unreadable);
    let records = Records::open(state.path(), lower).unwrap();
    assert_eq!(records.proof("airk-alpha"), Proof::None);
    assert!(
        read::<Left>(records.dir().unwrap(), LEFT)
            .unwrap()
            .is_none()
    );
}

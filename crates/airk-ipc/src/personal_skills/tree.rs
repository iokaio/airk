// SPDX-License-Identifier: Apache-2.0
//! Looking at one skill folder without following a link, and removing exactly
//! the files that AIRK wrote.
use crate::endpoint::{create_private_child, create_private_file_at, require_unshared_handle};
use airk_core::{
    identity::Sha256Digest,
    personal_skills::{SkillFileRow, SkillFileState},
    skill_catalog::Skill,
};
use airk_process::directory::{EntryKind, ObjectIdentity, OpenedDirectory, identity};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// A package file is a few KiB. A larger file is not one of them.
const MAX_FILE_BYTES: u64 = 64 * 1024;
const MAX_ENTRIES: usize = 256;
const MAX_DEPTH: usize = 4;
/// Virus scanners and clients open new files for a moment.
pub(super) const FILE_WAIT: Duration = Duration::from_secs(1);
pub(super) const RETRY: Duration = Duration::from_millis(50);

/// One file as a receipt records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FileRecord {
    pub path: String,
    pub bytes: u64,
    pub sha256: Sha256Digest,
}

pub(super) fn package(skill: &Skill) -> Vec<FileRecord> {
    skill
        .files
        .iter()
        .map(|file| FileRecord {
            path: file.path.clone(),
            bytes: file.bytes as u64,
            sha256: file.sha256,
        })
        .collect()
}

/// A directory opened without following a link. The path serves messages and
/// a second opening. Work inside the directory uses the open object.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub dir: OpenedDirectory,
    pub path: PathBuf,
}

impl Place {
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            dir: OpenedDirectory::open(path)?,
            path: path.into(),
        })
    }

    pub fn child(&self, name: &str) -> io::Result<Self> {
        Ok(Self {
            dir: self.dir.open_child(OsStr::new(name))?,
            path: self.path.join(name),
        })
    }

    /// Create a private directory. An existing entry refuses.
    pub fn make(&self, name: &str) -> Result<Self> {
        require_unshared_handle(self.dir.as_file())?;
        Ok(Self {
            dir: create_private_child(&self.dir, OsStr::new(name))?,
            path: self.path.join(name),
        })
    }

    pub fn id(&self) -> Result<String> {
        Ok(object_text(&self.dir.identity()?))
    }

    /// `None` when nothing has this name.
    pub fn kind(&self, name: &str) -> io::Result<Option<EntryKind>> {
        match self.dir.entry_kind(OsStr::new(name)) {
            Ok(kind) => Ok(Some(kind)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn object_text(identity: &ObjectIdentity) -> String {
    match identity {
        ObjectIdentity::Windows {
            volume_serial,
            file_id,
        } => format!(
            "windows-{volume_serial:x}-{:032x}",
            u128::from_be_bytes(*file_id)
        ),
        ObjectIdentity::Unix { device, inode } => format!("unix-{device:x}-{inode:x}"),
    }
}

/// Another file system stands under this name. Windows shows such a folder as
/// a reparse point instead.
fn mounted(above: &Place, below: &Place) -> io::Result<bool> {
    Ok(match (above.dir.identity()?, below.dir.identity()?) {
        (
            ObjectIdentity::Unix { device: above, .. },
            ObjectIdentity::Unix { device: below, .. },
        ) => above != below,
        _ => false,
    })
}

/// What stands under one name.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Entry {
    Missing,
    /// A link, a junction, a mounted folder or another redirection.
    Linked,
    NotAFolder,
    Unreadable,
    WritableByOthers,
    Folder(Contents),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct FileSeen {
    id: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Contents {
    pub id: String,
    pub files: BTreeMap<String, FileSeen>,
    /// Every directory below the folder, with its object.
    folders: BTreeMap<String, String>,
    /// What can be no part of a package: links, aliases, mounted folders,
    /// large or locked files, extra data streams, and names that are not
    /// UTF-8.
    other: BTreeSet<String>,
}

pub(super) fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

#[derive(Debug)]
struct Shared;

impl std::fmt::Display for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("another account can change this skill")
    }
}

impl std::error::Error for Shared {}

pub(super) fn look(parent: &Place, name: &str) -> Entry {
    match parent.kind(name) {
        Ok(None) => return Entry::Missing,
        Ok(Some(EntryKind::Directory)) => {}
        Ok(Some(EntryKind::Redirected)) => return Entry::Linked,
        Ok(Some(EntryKind::File | EntryKind::Other)) => return Entry::NotAFolder,
        Err(_) => return Entry::Unreadable,
    }
    let read = || -> Result<Option<Contents>> {
        let folder = parent.child(name)?;
        if mounted(parent, &folder)? {
            return Ok(None);
        }
        let mut contents = Contents {
            id: folder.id()?,
            files: BTreeMap::new(),
            folders: BTreeMap::new(),
            other: BTreeSet::new(),
        };
        walk(&folder, "", 1, &mut contents)?;
        // Unix does not pin names, so make sure that this one still leads to
        // the object that was read.
        ensure!(
            parent.child(name)?.id()? == contents.id,
            "the folder changed while it was read"
        );
        Ok(Some(contents))
    };
    match read() {
        Ok(Some(contents)) => Entry::Folder(contents),
        Ok(None) => Entry::Linked,
        Err(error) if error.is::<Shared>() => Entry::WritableByOthers,
        Err(_) => Entry::Unreadable,
    }
}

fn walk(folder: &Place, prefix: &str, depth: usize, contents: &mut Contents) -> Result<()> {
    require_unshared_handle(folder.dir.as_file()).map_err(|_| Shared)?;
    #[cfg(windows)]
    if airk_process::directory::directory_has_streams(folder.dir.as_file())? {
        // A name that no file has. The stream belongs to the folder itself.
        contents.other.insert(format!("{prefix}:"));
    }
    for name in folder.dir.entry_names(MAX_ENTRIES)? {
        let total = contents.files.len() + contents.folders.len() + contents.other.len();
        ensure!(total < MAX_ENTRIES, "the folder has too many entries");
        let Some(name) = name.to_str() else {
            let shown = name.to_string_lossy();
            contents.other.insert(format!("{prefix}{shown}"));
            continue;
        };
        let relative = format!("{prefix}{name}");
        match folder.dir.entry_kind(OsStr::new(name))? {
            EntryKind::Directory if depth < MAX_DEPTH => {
                let child = folder.child(name)?;
                if mounted(folder, &child)? {
                    contents.other.insert(relative);
                } else {
                    walk(&child, &format!("{relative}/"), depth + 1, contents)?;
                    contents.folders.insert(relative, child.id()?);
                }
            }
            EntryKind::File => match read_file(folder, name) {
                Ok(seen) => {
                    contents.files.insert(relative, seen);
                }
                Err(error) if error.is::<Shared>() => return Err(error),
                Err(_) => {
                    contents.other.insert(relative);
                }
            },
            EntryKind::Directory | EntryKind::Redirected | EntryKind::Other => {
                contents.other.insert(relative);
            }
        }
    }
    Ok(())
}

/// One regular file with one name and only its default data stream.
fn read_file(folder: &Place, name: &str) -> Result<FileSeen> {
    let mut file = folder.dir.open_regular_file(OsStr::new(name))?;
    require_unshared_handle(&file).map_err(|_| Shared)?;
    #[cfg(windows)]
    folder.dir.require_default_stream(OsStr::new(name), &file)?;
    seen(&mut file)?.context("the file is too large for a skill")
}

/// The object and the bytes behind one handle. `None` for a large file.
fn seen(file: &mut File) -> Result<Option<FileSeen>> {
    let id = object_text(&identity(file)?);
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= MAX_FILE_BYTES).then_some(FileSeen { id, bytes }))
}

fn parents(files: &[FileRecord]) -> BTreeSet<String> {
    let mut folders = BTreeSet::new();
    for file in files {
        let mut path = file.path.as_str();
        while let Some((parent, _)) = path.rsplit_once('/') {
            folders.insert(parent.to_owned());
            path = parent;
        }
    }
    folders
}

fn is(bytes: &[u8], record: &FileRecord) -> bool {
    bytes.len() as u64 == record.bytes && digest(bytes) == record.sha256
}

impl Contents {
    /// Exactly these files and directories, and nothing else.
    pub fn equals(&self, files: &[FileRecord]) -> bool {
        self.differences(files).is_empty()
    }

    pub fn differences(&self, files: &[FileRecord]) -> Vec<SkillFileRow> {
        let mut rows = BTreeMap::new();
        for file in files {
            let state = match self.files.get(&file.path) {
                Some(seen) if is(&seen.bytes, file) => continue,
                Some(_) => SkillFileState::Changed,
                // A link or a locked file under the name of a package file.
                None if self.other.contains(&file.path) => SkillFileState::Changed,
                None => SkillFileState::Missing,
            };
            rows.insert(file.path.clone(), state);
        }
        let known: BTreeSet<&str> = files.iter().map(|file| file.path.as_str()).collect();
        let expected = parents(files);
        let extra = self
            .files
            .keys()
            .chain(&self.other)
            .filter(|path| !known.contains(path.as_str()))
            .chain(self.folders.keys().filter(|path| !expected.contains(*path)));
        for path in extra {
            rows.insert(path.clone(), SkillFileState::Extra);
        }
        rows.into_iter()
            .map(|(path, state)| SkillFileRow { path, state })
            .collect()
    }

    /// The facts that a review is bound to.
    pub fn stamp(&self) -> serde_json::Value {
        let files: Vec<_> = self
            .files
            .iter()
            .map(|(path, seen)| (path, &seen.id, digest(&seen.bytes)))
            .collect();
        serde_json::json!([self.id, files, self.folders, self.other])
    }
}

/// Windows cannot delete an entry while a scanner has it open.
fn patiently(mut act: impl FnMut() -> Result<bool>) -> Result<bool> {
    let started = Instant::now();
    loop {
        let result = act();
        if !cfg!(windows) || result.is_ok() || started.elapsed() >= FILE_WAIT {
            return result;
        }
        std::thread::sleep(RETRY);
    }
}

/// Delete `name` if it is still exactly this copy, with the same objects and
/// bytes. `false` when it is not; it then stays as it is.
pub(super) fn discard(parent: &Place, name: &str, copy: &Contents) -> Result<bool> {
    match look(parent, name) {
        Entry::Missing => return Ok(true),
        Entry::Folder(contents) if contents == *copy => {}
        _ => return Ok(false),
    }
    for (path, seen) in &copy.files {
        let (folder, leaf) = split(path);
        let folder = descend(parent.child(name)?, folder)?;
        if !patiently(|| remove_file(&folder, leaf, seen))? {
            return Ok(false);
        }
    }
    // Deepest first, because a parent sorts before its children.
    for (path, id) in copy.folders.iter().rev() {
        let (folder, leaf) = split(path);
        if !remove_empty(&descend(parent.child(name)?, folder)?, leaf, id)? {
            return Ok(false);
        }
    }
    remove_empty(parent, name, &copy.id)
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn descend(mut place: Place, folder: &str) -> io::Result<Place> {
    for name in folder.split('/').filter(|name| !name.is_empty()) {
        place = place.child(name)?;
    }
    Ok(place)
}

/// Delete one file if it is still the object with the bytes that were seen.
/// Windows checks and deletes through one handle. Unix checks the name again
/// directly before it unlinks it in the pinned directory.
fn remove_file(place: &Place, name: &str, expected: &FileSeen) -> Result<bool> {
    #[cfg(windows)]
    {
        Ok(place.dir.remove_verified_file(OsStr::new(name), |file| {
            let now = seen(file).map_err(|error| io::Error::other(error.to_string()))?;
            Ok(now.as_ref() == Some(expected))
        })?)
    }
    #[cfg(unix)]
    {
        if read_file(place, name)? != *expected {
            return Ok(false);
        }
        place.dir.unlink_file(OsStr::new(name))?;
        Ok(true)
    }
}

/// Remove one directory if it is still this object and is empty. Windows also
/// checks for data streams, on the handle that deletes.
pub(super) fn remove_empty(parent: &Place, name: &str, id: &str) -> Result<bool> {
    patiently(|| remove_empty_now(parent, name, id))
}

fn remove_empty_now(parent: &Place, name: &str, id: &str) -> Result<bool> {
    let now = parent.child(name)?;
    if now.id()? != id || !now.dir.entry_names(MAX_ENTRIES)?.is_empty() {
        return Ok(false);
    }
    #[cfg(windows)]
    {
        let expected = now.dir.identity()?;
        // An open directory cannot be removed on Windows.
        drop(now);
        Ok(parent
            .dir
            .remove_verified_directory(OsStr::new(name), |child| {
                Ok(identity(child)? == expected
                    && !airk_process::directory::directory_has_streams(child)?)
            })?)
    }
    #[cfg(unix)]
    {
        parent.dir.unlink_empty_directory(OsStr::new(name))?;
        Ok(true)
    }
}

/// The object that has a name now. `None` for a link and anything else that is
/// no plain folder or file.
pub(super) fn object(parent: &Place, name: &str) -> Option<String> {
    match parent.kind(name).ok()?? {
        EntryKind::Directory => parent.child(name).ok()?.id().ok(),
        EntryKind::File => {
            let file = parent.dir.open_file(OsStr::new(name)).ok()?;
            Some(object_text(&identity(&file).ok()?))
        }
        EntryKind::Redirected | EntryKind::Other => None,
    }
}

/// Write one complete package as `name` and read it back.
pub(super) fn write_package(parent: &Place, name: &str, skill: &Skill) -> Result<Contents> {
    let root = parent.make(name)?;
    let files = package(skill);
    for folder in parents(&files) {
        let (above, leaf) = split(&folder);
        descend(root.clone(), above)?.make(leaf)?;
    }
    for file in &skill.files {
        let (folder, leaf) = split(&file.path);
        let place = descend(root.clone(), folder)?;
        let mut written = create_private_file_at(&place.dir, OsStr::new(leaf))?;
        written.write_all(file.text.as_bytes())?;
        written.sync_all()?;
        drop(written);
        place.dir.sync_all()?;
    }
    root.dir.sync_all()?;
    let id = root.id()?;
    drop(root);
    match look(parent, name) {
        Entry::Folder(copy) if copy.id == id && copy.equals(&files) => Ok(copy),
        _ => anyhow::bail!("the new copy is not what AIRK wrote"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::PrivateTempDir;

    /// The last check before the deletion of one file or folder.
    #[test]
    fn another_object_under_the_name_is_not_deleted() {
        let root = PrivateTempDir::new().unwrap();
        let place = Place::open(root.path()).unwrap();
        let file = root.path().join("a.md");
        std::fs::write(&file, "text\n").unwrap();
        let checked = read_file(&place, "a.md").unwrap();
        // The first file stays, so that the new one cannot have its identity.
        std::fs::rename(&file, root.path().join("b.md")).unwrap();
        std::fs::write(&file, "text\n").unwrap();
        assert!(!remove_file(&place, "a.md", &checked).unwrap());
        assert!(file.exists());
        assert!(remove_file(&place, "b.md", &checked).unwrap());
        assert!(!root.path().join("b.md").exists());

        let id = place.make("folder").unwrap().id().unwrap();
        assert!(!remove_empty(&place, "folder", "another object").unwrap());
        std::fs::write(root.path().join("folder").join("a.md"), "").unwrap();
        assert!(!remove_empty(&place, "folder", &id).unwrap());
        std::fs::remove_file(root.path().join("folder").join("a.md")).unwrap();
        #[cfg(windows)]
        {
            let stream = root.path().join("folder:note");
            std::fs::write(&stream, "mine\n").unwrap();
            assert!(!remove_empty(&place, "folder", &id).unwrap());
            std::fs::remove_file(stream).unwrap();
        }
        assert!(remove_empty(&place, "folder", &id).unwrap());
        assert!(!root.path().join("folder").exists());
    }
}

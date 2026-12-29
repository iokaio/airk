// SPDX-License-Identifier: Apache-2.0
//! The private folder of one removal, until Setup has admitted that removal.
//! It holds a copy of the whole program. A removal that is refused before
//! admission deletes what it wrote there. Everything else stays, and so does
//! the folder around it.
use airk_core::identity::Sha256Digest;
use airk_process::directory::{ObjectIdentity, OpenedDirectory, identity};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Created by this process under a new name, and held open since. The handle,
/// not the name, says which folder may be deleted. Dropping this keeps the
/// folder: from admission on it belongs to the admitted removal.
pub(super) struct OwnFolder {
    parent: OpenedDirectory,
    name: OsString,
    held: OpenedDirectory,
    path: PathBuf,
    /// In the order of creation, so a folder comes before its entries.
    made: Vec<Made>,
}

/// One entry that this removal made, by the object and not by its name.
struct Made {
    /// Relative to the folder, with `/`.
    path: String,
    identity: ObjectIdentity,
    /// The exact bytes that were written. A folder has none.
    content: Option<Content>,
}

struct Content {
    sha256: Sha256Digest,
    bytes: u64,
}

/// Why a folder of this removal is still there.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Kept {
    /// It holds something that this removal did not write or cannot delete.
    Leftover,
    /// Nothing has its name any more.
    Moved,
    /// Its name may stand for another folder.
    Unproven,
}

impl OwnFolder {
    /// Refuses a name that is taken.
    pub(super) fn create(parent: &Path, name: &str) -> Result<Self> {
        let path = parent.join(name);
        let name = OsString::from(name);
        let parent = OpenedDirectory::open(parent)?;
        let held = airk_ipc::endpoint::create_root_at(&parent, &name)?;
        Ok(Self {
            parent,
            name,
            held,
            path,
            made: Vec::new(),
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn held(&self) -> &OpenedDirectory {
        &self.held
    }

    /// Make a private folder in `parent`, which stands at `path` without its
    /// last name. Refuses a name that is taken.
    pub(super) fn make_folder(
        &mut self,
        parent: &OpenedDirectory,
        path: &str,
    ) -> Result<OpenedDirectory> {
        let folder = airk_ipc::endpoint::create_root_at(parent, leaf(path))?;
        self.made.push(Made {
            path: path.into(),
            identity: folder.identity()?,
            content: None,
        });
        Ok(folder)
    }

    /// Make a private file in `parent`, which stands at `path` without its
    /// last name. Refuses a name that is taken.
    pub(super) fn make_file(
        &mut self,
        parent: &OpenedDirectory,
        path: &str,
    ) -> Result<NewFile<'_>> {
        let file = airk_ipc::endpoint::create_private_file_at(parent, leaf(path))?;
        let identity = identity(&file)?;
        let hash = Sha256::new();
        let content = self.made.push_mut(Made {
            path: path.into(),
            identity,
            content: Some(Content {
                sha256: digest_of(Sha256::new()),
                bytes: 0,
            }),
        });
        Ok(NewFile {
            file,
            hash,
            made: content,
        })
    }

    /// Write one complete file. It gets its name last, and it replaces nothing.
    pub(super) fn publish(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        let folder = self.held.clone();
        let temporary = format!("{name}.writing");
        let mut file = self.make_file(&folder, &temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        folder.publish_file(OsStr::new(&temporary), OsStr::new(name), false)?;
        if let Some(made) = self.made.last_mut() {
            made.path = name.into();
        }
        folder.sync_all()?;
        Ok(())
    }

    /// Whether nothing has this name in the folder.
    pub(super) fn lacks(&self, name: &str) -> bool {
        self.held
            .entry_kind(OsStr::new(name))
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    }

    /// Count a file of the admission program as this removal's own. The caller
    /// saw no such name before that program started, and read `bytes` after it
    /// ended.
    pub(super) fn adopt(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        let mut file = self.held.open_regular_file(OsStr::new(name))?;
        let content = Content {
            sha256: digest_of(Sha256::new_with_prefix(bytes)),
            bytes: bytes.len() as u64,
        };
        ensure!(content.matches(&mut file)?, "{name} changed");
        self.made.push(Made {
            path: name.into(),
            identity: identity(&file)?,
            content: Some(content),
        });
        Ok(())
    }

    /// Delete what this removal wrote, and then its folder if nothing is left
    /// in it. No link is followed.
    pub(super) fn delete(self) -> Result<(), Kept> {
        let Self {
            parent,
            name,
            held,
            made,
            ..
        } = self;
        require_same(&parent, &name, &held)?;
        for entry in made.iter().rev() {
            // What cannot be deleted keeps its folder, which is reported.
            let _ = entry.delete(&held);
        }
        remove_empty(&parent, &name, held)
    }
}

impl Made {
    fn delete(&self, held: &OpenedDirectory) -> Result<()> {
        let mut folder = held.clone();
        let (parents, name) = self.path.rsplit_once('/').unwrap_or(("", &self.path));
        for part in parents.split('/').filter(|part| !part.is_empty()) {
            folder = folder.open_child(OsStr::new(part))?;
        }
        let name = OsStr::new(name);
        match &self.content {
            None => remove_folder(&folder, name, self.identity),
            Some(content) => remove_file(&folder, name, |file| {
                Ok(identity(file)? == self.identity && content.matches(file)?)
            }),
        }
    }
}

impl Content {
    fn matches(&self, file: &mut File) -> io::Result<bool> {
        if file.metadata()?.len() != self.bytes {
            return Ok(false);
        }
        let mut hash = Sha256::new();
        let bytes = io::copy(&mut file.take(self.bytes.saturating_add(1)), &mut hash)?;
        Ok(bytes == self.bytes && digest_of(hash) == self.sha256)
    }
}

/// A file that is being written. Dropping it, also after a failed write,
/// records exactly the bytes that were written.
pub(super) struct NewFile<'a> {
    file: File,
    hash: Sha256,
    made: &'a mut Made,
}

impl NewFile<'_> {
    pub(super) fn set_permissions(&self, permissions: std::fs::Permissions) -> io::Result<()> {
        self.file.set_permissions(permissions)
    }

    pub(super) fn sync_all(&self) -> io::Result<()> {
        self.file.sync_all()
    }
}

impl Write for NewFile<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.file.write(bytes)?;
        self.hash.update(&bytes[..written]);
        if let Some(content) = &mut self.made.content {
            content.bytes += written as u64;
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Drop for NewFile<'_> {
    fn drop(&mut self) {
        if let Some(content) = &mut self.made.content {
            content.sha256 = digest_of(std::mem::take(&mut self.hash));
        }
    }
}

fn digest_of(hash: Sha256) -> Sha256Digest {
    Sha256Digest::from_bytes(hash.finalize().into())
}

fn leaf(path: &str) -> &OsStr {
    OsStr::new(path.rsplit_once('/').map_or(path, |(_, name)| name))
}

fn require_same(
    parent: &OpenedDirectory,
    name: &OsStr,
    held: &OpenedDirectory,
) -> Result<(), Kept> {
    match parent.open_child(name) {
        Ok(found) => match (found.identity(), held.identity()) {
            (Ok(found), Ok(own)) if found == own => Ok(()),
            _ => Err(Kept::Unproven),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Kept::Moved),
        Err(_) => Err(Kept::Unproven),
    }
}

/// The accepted file is the deleted one: `accept` reads the deleting handle.
#[cfg(windows)]
fn remove_file(
    folder: &OpenedDirectory,
    name: &OsStr,
    accept: impl FnOnce(&mut File) -> io::Result<bool>,
) -> Result<()> {
    ensure!(folder.remove_verified_file(name, accept)?, "another file");
    Ok(())
}

/// Unix can delete only a name. The name is compared again right before it
/// goes, which leaves a moment for another process of this user.
#[cfg(unix)]
fn remove_file(
    folder: &OpenedDirectory,
    name: &OsStr,
    accept: impl FnOnce(&mut File) -> io::Result<bool>,
) -> Result<()> {
    let mut file = folder.open_regular_file(name)?;
    ensure!(accept(&mut file)?, "another file");
    ensure!(
        identity(&folder.open_regular_file(name)?)? == identity(&file)?,
        "another file has taken its name"
    );
    folder.unlink_file(name)?;
    Ok(())
}

/// Both systems refuse a folder that has entries. Windows does not refuse one
/// that has data streams, and AIRK writes none to a folder.
#[cfg(windows)]
fn remove_folder(parent: &OpenedDirectory, name: &OsStr, own: ObjectIdentity) -> Result<()> {
    let removed = parent.remove_verified_directory(name, |folder| {
        Ok(identity(folder)? == own && !airk_process::directory::directory_has_streams(folder)?)
    })?;
    ensure!(removed, "another folder, or one with data streams");
    Ok(())
}

#[cfg(unix)]
fn remove_folder(parent: &OpenedDirectory, name: &OsStr, own: ObjectIdentity) -> Result<()> {
    ensure!(
        parent.open_child(name)?.identity()? == own,
        "another folder has taken its name"
    );
    parent.unlink_empty_directory(name)?;
    Ok(())
}

fn remove_empty(parent: &OpenedDirectory, name: &OsStr, held: OpenedDirectory) -> Result<(), Kept> {
    require_same(parent, name, &held)?;
    let own = held.identity().map_err(|_| Kept::Unproven)?;
    // On Windows the held handle refuses every deletion, also this one.
    #[cfg(windows)]
    drop(held);
    let removed = remove_folder(parent, name, own);
    #[cfg(unix)]
    drop(held);
    removed.map_err(|_| Kept::Leftover)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name stands for a folder that this value did not make.
    #[test]
    fn a_folder_that_is_not_its_own_is_kept_without_advice_to_delete_it() {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().canonicalize().unwrap().join("private");
        airk_ipc::endpoint::prepare_root(&parent).unwrap();
        let mut own = OwnFolder::create(&parent, "airk-setup-made").unwrap();
        let other = parent.join("airk-setup-other");
        airk_ipc::endpoint::prepare_root(&other).unwrap();
        std::fs::write(other.join("keep.txt"), b"keep").unwrap();
        own.name = "airk-setup-other".into();
        own.path = other.clone();
        let refusal = super::super::failed("Close AIRK first.");
        let line = super::super::withdraw(own, Path::new("/programs/AIRK"), refusal);
        assert_eq!(std::fs::read(other.join("keep.txt")).unwrap(), b"keep");
        assert_eq!(line.code, "uninstall_not_started");
        assert_eq!(
            line.message,
            format!(
                "Close AIRK first. AIRK could not confirm that the folder {} is its own temporary folder, so it did not delete it. Do not delete it unless you know what is in it.",
                super::super::plain(&other)
            )
        );
    }

    fn own_folder() -> (tempfile::TempDir, OwnFolder) {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().canonicalize().unwrap().join("private");
        airk_ipc::endpoint::prepare_root(&parent).unwrap();
        let own = OwnFolder::create(&parent, "airk-setup-made").unwrap();
        (home, own)
    }

    /// A write stops in the middle of a file.
    #[test]
    fn a_partly_written_file_is_deleted_and_a_changed_one_is_kept() {
        for (later, kept) in [
            (None, Ok(())),
            (Some(&b"first half, and more"[..]), Err(Kept::Leftover)),
            (Some(b"FIRST half"), Err(Kept::Leftover)),
        ] {
            let (_home, mut own) = own_folder();
            let root = own.held().clone();
            let sub = own.make_folder(&root, "copy").unwrap();
            let mut file = own.make_file(&sub, "copy/large").unwrap();
            file.write_all(b"first ").unwrap();
            file.write_all(b"half").unwrap();
            drop(file);
            drop((sub, root));
            let folder = own.path().to_owned();
            let large = folder.join("copy").join("large");
            assert_eq!(std::fs::read(&large).unwrap(), b"first half");
            if let Some(bytes) = later {
                std::fs::write(&large, bytes).unwrap();
            }
            assert_eq!(own.delete(), kept);
            assert_eq!(folder.exists(), later.is_some());
            if let Some(bytes) = later {
                assert_eq!(std::fs::read(&large).unwrap(), bytes);
            }
        }
    }

    /// The second name keeps the bytes, so a hard link is somebody's file.
    #[test]
    fn a_file_with_a_second_name_is_kept() {
        let (_home, mut own) = own_folder();
        own.publish("operation.json", b"request").unwrap();
        let folder = own.path().to_owned();
        std::fs::hard_link(folder.join("operation.json"), folder.join("second")).unwrap();
        assert_eq!(own.delete(), Err(Kept::Leftover));
        for name in ["operation.json", "second"] {
            assert_eq!(std::fs::read(folder.join(name)).unwrap(), b"request");
        }
    }

    #[test]
    fn a_name_that_is_taken_is_never_replaced() {
        let (_home, mut own) = own_folder();
        let folder = own.path().to_owned();
        std::fs::write(folder.join("operation.json"), b"other").unwrap();
        own.publish("operation.json", b"request").unwrap_err();
        assert_eq!(own.delete(), Err(Kept::Leftover));
        assert_eq!(
            std::fs::read(folder.join("operation.json")).unwrap(),
            b"other"
        );
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }
}

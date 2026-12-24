// SPDX-License-Identifier: Apache-2.0
//! A private, verified copy of the installer that the user named.
//!
//! The named file is opened once and copied from that handle. Everything after
//! this looks only at the copy, which stays open until the installer starts. A
//! change of the named file therefore changes nothing.
use airk_core::identity::Sha256Digest;
use airk_process::directory::{self, OpenedDirectory};
use anyhow::{Context, ensure};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// The bound of `scripts/package-standalone-linux.py` for a whole installer.
pub(super) const MAX_INSTALLER_BYTES: u64 = (4 << 30) + (1 << 20);

/// The private folder of one repair is this and a random identity.
const PREFIX: &str = "airk-repair-";

pub(super) struct Custody {
    folder: OpenedDirectory,
    root: PathBuf,
    name: String,
    /// On Windows this handle refuses every write, rename and deletion.
    copy: File,
    sha256: Sha256Digest,
}

fn hash(mut from: impl Read, mut to: impl Write) -> io::Result<(Sha256Digest, u64)> {
    let mut hash = Sha256::new();
    let mut block = vec![0; 1 << 20];
    let mut bytes = 0;
    loop {
        let read = from.read(&mut block)?;
        if read == 0 {
            return Ok((Sha256Digest::from_bytes(hash.finalize().into()), bytes));
        }
        hash.update(&block[..read]);
        to.write_all(&block[..read])?;
        bytes += read as u64;
    }
}

/// A new folder that only this user can open. On Windows a temporary folder may
/// let other accounts write to it. The open handles keep every parent in place
/// until the installer starts, and the new folder has its own access list.
#[cfg(windows)]
fn private_folder(
    parent: &OpenedDirectory,
    root: &Path,
    name: &str,
) -> anyhow::Result<OpenedDirectory> {
    airk_ipc::endpoint::prepare_root(root)?;
    let folder = parent.open_child(OsStr::new(name))?;
    airk_ipc::endpoint::require_private_directory_handle(folder.as_file())?;
    Ok(folder)
}

#[cfg(unix)]
fn private_folder(
    parent: &OpenedDirectory,
    root: &Path,
    name: &str,
) -> anyhow::Result<OpenedDirectory> {
    let folder = airk_ipc::endpoint::create_root_at(parent, OsStr::new(name))?;
    // System tools open the copy by its path. Only this user and root may be
    // able to exchange a name in that path. A sticky folder such as `/tmp` is fine.
    airk_ipc::endpoint::require_existing_root(root).inspect_err(|_| {
        let _ = std::fs::remove_dir(root);
    })?;
    Ok(folder)
}

/// Remove the copies of earlier Windows repairs. Windows keeps the file of a
/// running program, so an installer cannot remove its own copy, and `repair`
/// ends before the installer does.
///
/// A folder goes only when it has the name, the access list and the content that
/// a repair gives it, and when Windows permits the installer to be deleted, which
/// proves that it runs no more. Everything else stays, without an error.
#[cfg(windows)]
pub(super) fn remove_finished(parent: &Path) {
    let Ok(parent) = std::path::absolute(parent) else {
        return;
    };
    let (Ok(held), Ok(entries)) = (OpenedDirectory::open(&parent), std::fs::read_dir(&parent))
    else {
        return;
    };
    for name in entries.flatten().map(|entry| entry.file_name()) {
        let id = name.to_str().and_then(|name| name.strip_prefix(PREFIX));
        if id.is_some_and(|id| id.parse::<airk_core::identity::Incarnation>().is_ok()) {
            let _ = remove_finished_copy(&held, &parent.join(&name), &name);
        }
    }
}

#[cfg(windows)]
fn remove_finished_copy(parent: &OpenedDirectory, root: &Path, name: &OsStr) -> anyhow::Result<()> {
    let folder = parent.open_child(name)?;
    airk_ipc::endpoint::require_private_directory_handle(folder.as_file())?;
    let identity = folder.identity()?;
    let mut names = std::fs::read_dir(root)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    // The installer first: while it runs, nothing of its folder is removed.
    names.sort_by_key(|name| *name == super::RESULT_FILE);
    let installer = |name: &OsStr| {
        name.to_str()
            .is_some_and(|name| name.starts_with("airk-") && name.ends_with("-installer.exe"))
    };
    ensure!(
        names
            .iter()
            .enumerate()
            .all(|(index, name)| *name == super::RESULT_FILE || index == 0 && installer(name)),
        "the folder holds something else"
    );
    for name in &names {
        folder.remove_file_if(name, |file, proof| {
            airk_ipc::endpoint::require_private_pending_metadata_handle(file, proof)
                .map(|()| true)
                .map_err(|error| io::Error::other(error.to_string()))
        })?;
    }
    drop(folder);
    parent.remove_child_if_matches(name, identity)?;
    Ok(())
}

impl Custody {
    /// Copy `installer` into a new folder below `parent` that only this user
    /// can open. `installer` is absolute and `name` is its checked file name.
    pub(super) fn take(installer: &Path, name: &str, parent: &Path) -> anyhow::Result<Self> {
        let source = installer.parent().context("the installer has no folder")?;
        // Only the folder may be reached through a link; the file may not be one.
        let source = OpenedDirectory::open(&source.canonicalize()?)
            .context("copy the installer to a folder on this computer first")?;
        let source = source.open_regular_file(OsStr::new(name))?;
        let size = source.metadata()?.len();
        ensure!(
            (1..=MAX_INSTALLER_BYTES).contains(&size),
            "its size is not that of an AIRK installer"
        );

        let parent = if cfg!(unix) {
            parent.canonicalize()?
        } else {
            std::path::absolute(parent)?
        };
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|error| anyhow::anyhow!("{error}"))?;
        let child = format!(
            "{PREFIX}{}",
            airk_core::identity::Incarnation::from_bytes(nonce)
        );
        let root = parent.join(&child);
        let folder = private_folder(&OpenedDirectory::open(&parent)?, &root, &child)
            .with_context(|| format!("no private folder in {}", parent.display()))?;
        Self::fill(source, size, folder, root.clone(), name).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&root);
        })
    }

    fn fill(
        source: File,
        size: u64,
        folder: OpenedDirectory,
        root: PathBuf,
        name: &str,
    ) -> anyhow::Result<Self> {
        let mut output = airk_ipc::endpoint::create_private_file_at(&folder, OsStr::new(name))?;
        let written = hash(source.take(size + 1), &mut output)
            .with_context(|| format!("the installer could not be copied to {}", root.display()))?;
        output.sync_all()?;
        drop(output);
        let copy = folder.open_executable(OsStr::new(name))?;
        let custody = Self {
            sha256: written.0,
            folder,
            root,
            name: name.into(),
            copy,
        };
        ensure!(
            written.1 == size && custody.read_again()? == written,
            "the installer changed while it was copied"
        );
        Ok(custody)
    }

    fn read_again(&self) -> io::Result<(Sha256Digest, u64)> {
        let mut copy = &self.copy;
        copy.seek(SeekFrom::Start(0))?;
        hash(copy, io::sink())
    }

    /// The name still means the copy that was verified, with the same bytes.
    pub(super) fn require_unchanged(&self) -> anyhow::Result<()> {
        let named = self.folder.open_regular_file(OsStr::new(&self.name))?;
        ensure!(
            directory::identity(&named)? == directory::identity(&self.copy)?
                && self.read_again()?.0 == self.sha256,
            "the private copy of the installer changed before it was started"
        );
        Ok(())
    }

    /// A new empty file beside the copy that only this user can read, whatever
    /// the umask of the tool that fills it.
    pub(super) fn private_file(&self, name: &str) -> anyhow::Result<PathBuf> {
        airk_ipc::endpoint::create_private_file_at(&self.folder, OsStr::new(name))?;
        Ok(self.root.join(name))
    }

    /// This run's private folder. It also holds the result.
    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    pub(super) fn path(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    pub(super) const fn sha256(&self) -> Sha256Digest {
        self.sha256
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Remove approved payload names only inside the original opened program root.
use airk_core::identity::Sha256Digest;
use airk_process::directory::OpenedDirectory;
use anyhow::{Result, ensure};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read},
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    Absent,
    Changed,
    Removed,
}

fn matches(file: &mut File, digest: Sha256Digest, bytes: Option<u64>) -> io::Result<bool> {
    use sha2::{Digest, Sha256};
    let limit =
        bytes.unwrap_or(airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES as u64);
    let length = file.metadata()?.len();
    if length > limit || bytes.is_some_and(|bytes| bytes != length) {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    let read = io::copy(&mut file.take(limit.saturating_add(1)), &mut hash)?;
    Ok(read == length && Sha256Digest::from_bytes(hash.finalize().into()) == digest)
}

fn parent(root: &OpenedDirectory, relative: &str) -> Result<(OpenedDirectory, String)> {
    ensure!(
        airk_core::install_record::payload_inventory::relative_inside(relative),
        "program removal path is invalid"
    );
    let mut parts = relative.split('/').peekable();
    let mut parent = root.clone();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return Ok((parent, part.to_owned()));
        }
        parent = parent.open_child(OsStr::new(part))?;
    }
    anyhow::bail!("program removal path is empty")
}

pub(crate) fn remove(
    root: &OpenedDirectory,
    relative: &str,
    digest: Sha256Digest,
    bytes: Option<u64>,
) -> Result<Removal> {
    remove_where(root, relative, |file| matches(file, digest, bytes))
}

/// Remove one private file if `ours` recognizes its content.
pub(crate) fn remove_where(
    root: &OpenedDirectory,
    relative: &str,
    ours: impl FnOnce(&mut File) -> io::Result<bool>,
) -> Result<Removal> {
    let (parent, name) = match parent(root, relative) {
        Ok(parent) => parent,
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(Removal::Absent);
        }
        Err(error) => return Err(error),
    };
    #[cfg(windows)]
    let outcome = parent.remove_file_if(OsStr::new(&name), |file, proof| {
        airk_ipc::endpoint::require_private_pending_metadata_handle(file, proof)
            .map_err(|error| io::Error::other(format!("{error:#}")))?;
        parent.require_default_stream(OsStr::new(&name), file)?;
        ours(file)
    });
    #[cfg(unix)]
    let outcome = unix(&parent, &name, ours);
    match outcome {
        Ok(true) => Ok(Removal::Removed),
        Ok(false) => Ok(Removal::Changed),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Removal::Absent),
        Err(error) => Err(error.into()),
    }
}

#[cfg(unix)]
fn unix(
    parent: &OpenedDirectory,
    name: &str,
    ours: impl FnOnce(&mut File) -> io::Result<bool>,
) -> io::Result<bool> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::MetadataExt,
        },
    };
    let name = CString::new(name).map_err(io::Error::other)?;
    // SAFETY: held original directory fd, one terminated child, nofollow flags.
    let fd = unsafe {
        libc::openat(
            parent.as_file().as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful openat returned an unowned fresh descriptor.
    let mut file = unsafe { File::from_raw_fd(fd) };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || !ours(&mut file)? {
        return Ok(false);
    }
    // Approved tracked name inside the original parent object; not an atomic
    // digest+unlink claim against arbitrary same-user writers on Unix.
    // SAFETY: unlink one child of the held parent; never follows its target.
    if unsafe { libc::unlinkat(parent.as_file().as_raw_fd(), name.as_ptr(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    parent.sync_all()?;
    Ok(true)
}

pub(crate) fn open_folder(root: &OpenedDirectory, relative: &str) -> Result<OpenedDirectory> {
    let (parent, name) = parent(root, relative)?;
    let child = parent.open_child(OsStr::new(&name))?;
    require_program_folder(child.as_file())?;
    Ok(child)
}

fn require_program_folder(file: &File) -> Result<()> {
    #[cfg(windows)]
    airk_ipc::endpoint::require_private_directory_handle(file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata()?;
        // SAFETY: geteuid reads the ownership class of the calling process.
        let owner = unsafe { libc::geteuid() };
        ensure!(
            metadata.is_dir() && metadata.uid() == owner && metadata.mode() & 0o022 == 0,
            "program directory is not protected by its owner"
        );
    }
    Ok(())
}

pub(crate) fn remove_folder(
    root: &OpenedDirectory,
    relative: &str,
    expected: airk_process::directory::ObjectIdentity,
) -> Result<()> {
    let (parent, name) = parent(root, relative)?;
    #[cfg(windows)]
    {
        remove_verified_empty_child(&parent, OsStr::new(&name), expected)
    }
    #[cfg(unix)]
    remove_unix_empty_child(&parent, OsStr::new(&name), expected, require_program_folder)
}

/// The caller owns setup exclusion and the parent. On Unix, recheck the
/// live child identity and remove only an empty directory relative to that
/// parent. POSIX does not provide atomic directory disposition by handle.
pub(crate) fn remove_verified_empty_child(
    parent: &OpenedDirectory,
    name: &OsStr,
    expected: airk_process::directory::ObjectIdentity,
) -> Result<()> {
    #[cfg(windows)]
    {
        parent
            .remove_child_if_matches(name, expected)
            .map_err(Into::into)
    }
    #[cfg(unix)]
    remove_unix_empty_child(
        parent,
        name,
        expected,
        airk_ipc::endpoint::require_private_directory_handle,
    )
}

#[cfg(unix)]
fn remove_unix_empty_child(
    parent: &OpenedDirectory,
    name: &OsStr,
    expected: airk_process::directory::ObjectIdentity,
    require_child: fn(&File) -> Result<()>,
) -> Result<()> {
    use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
    airk_ipc::endpoint::require_protected_parent_handle(parent.as_file())?;
    let child = parent.open_child(name)?;
    require_child(child.as_file())?;
    let actual = child.identity()?;
    let airk_process::directory::ObjectIdentity::Unix { device, .. } = actual else {
        anyhow::bail!("unrecognized Unix directory identity");
    };
    ensure!(
        actual == expected
            && matches!(parent.identity()?, airk_process::directory::ObjectIdentity::Unix { device: parent_device, .. } if parent_device == device),
        "directory removal identity changed"
    );
    let name = std::ffi::CString::new(name.as_bytes())?;
    // SAFETY: the parent and child descriptors are live, and name is a
    // validated single component. AT_REMOVEDIR refuses files, links and
    // nonempty directories without traversing any of them.
    if unsafe {
        libc::unlinkat(
            parent.as_file().as_raw_fd(),
            name.as_ptr(),
            libc::AT_REMOVEDIR,
        )
    } != 0
    {
        return Err(io::Error::last_os_error().into());
    }
    parent.sync_all()?;
    Ok(())
}

pub(crate) fn empty_folder(root: &OpenedDirectory, relative: &str) -> Result<()> {
    let expected = open_folder(root, relative)?.identity()?;
    remove_folder(root, relative, expected)
}

#[cfg(test)]
mod tests;

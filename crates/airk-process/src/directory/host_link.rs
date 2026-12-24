// SPDX-License-Identifier: Apache-2.0
//! Host links on Linux. Some systems put the home folders behind a symbolic
//! link, such as `/home -> var/home`. A walk follows such a link above the
//! folder that it opens, when only the system administrator can make or change
//! it. Every other link refuses as before.
use super::{Node, OpenedDirectory, open_node};
use std::{
    ffi::{CString, OsStr, OsString},
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::MetadataExt,
        },
    },
    path::{Component, PathBuf},
    sync::Arc,
};

/// Links followed in one walk. It ends a loop.
pub(super) const LINKS: usize = 8;

/// Whether a link with the owner `link` is a host link. `folders` are the
/// owner and mode of every folder on the way to it, the root included.
pub(super) type Trust = fn(link: u32, folders: &[(u32, u32)]) -> bool;

/// The link and every folder on the way to it belong to root, and no group and
/// no other account may write to these folders. An access list with a writer
/// shows as group write. For the root account nothing is a host link, because
/// root also owns what AIRK makes.
pub(super) fn administrators(link: u32, folders: &[(u32, u32)]) -> bool {
    // SAFETY: scalar effective identity query without pointers.
    let user = unsafe { libc::geteuid() };
    only_the_administrator(user, link, folders)
}

fn only_the_administrator(user: u32, link: u32, folders: &[(u32, u32)]) -> bool {
    user != 0
        && link == 0
        && folders
            .iter()
            .all(|(owner, mode)| *owner == 0 && mode & 0o022 == 0)
}

/// The folder that the link `name` below `from` leads to. `refused` is the
/// error of the ordinary open and stays the answer unless a trusted link is
/// there.
pub(super) fn follow(
    from: &OpenedDirectory,
    name: &OsStr,
    refused: io::Error,
    links: &mut usize,
    trust: Trust,
) -> io::Result<OpenedDirectory> {
    Ok(OpenedDirectory {
        path: from.path.join(name),
        node: through(&from.node, name, refused, links, trust)?,
    })
}

fn through(
    at: &Arc<Node>,
    name: &OsStr,
    refused: io::Error,
    links: &mut usize,
    trust: Trust,
) -> io::Result<Arc<Node>> {
    if refused.raw_os_error() != Some(libc::ENOTDIR) {
        return Err(refused);
    }
    let Some((owner, target)) = link_at(&at.file, name)? else {
        return Err(refused);
    };
    let folders = std::iter::successors(Some(at), |node| node.parent.as_ref())
        .map(|node| {
            let metadata = node.file.metadata()?;
            Ok((metadata.uid(), metadata.mode()))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let Some(left) = links.checked_sub(1).filter(|_| trust(owner, &folders)) else {
        return Err(refused);
    };
    *links = left;
    // `..` goes back along the folders that this walk opened.
    let mut at = Arc::clone(at);
    for part in target.components() {
        match part {
            Component::RootDir => {
                while let Some(parent) = &at.parent {
                    at = Arc::clone(parent);
                }
            }
            Component::ParentDir => {
                if let Some(parent) = &at.parent {
                    at = Arc::clone(parent);
                }
            }
            Component::Normal(name) => {
                at = match open_node(&at, name, &target) {
                    Ok(node) => node,
                    Err(refused) => through(&at, name, refused, links, trust)?,
                };
            }
            Component::CurDir | Component::Prefix(_) => {}
        }
    }
    Ok(at)
}

/// The owner and target of the link `name` below `folder`, both read from the
/// link's own handle. `None` when the name is not a link.
fn link_at(folder: &File, name: &OsStr) -> io::Result<Option<(u32, PathBuf)>> {
    let name = CString::new(name.as_bytes()).map_err(io::Error::other)?;
    // SAFETY: a live directory and one terminated name; O_PATH with O_NOFOLLOW
    // opens the link itself and returns a fresh descriptor.
    let fd = unsafe {
        libc::openat(
            folder.as_raw_fd(),
            name.as_ptr(),
            libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful openat returned an unowned fresh descriptor.
    let link = unsafe { File::from_raw_fd(fd) };
    let metadata = link.metadata()?;
    if !metadata.file_type().is_symlink() {
        return Ok(None);
    }
    let mut target = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: the empty name reads the held link into the whole live buffer.
    let length = unsafe {
        libc::readlinkat(
            link.as_raw_fd(),
            c"".as_ptr(),
            target.as_mut_ptr().cast(),
            target.len(),
        )
    };
    let length = usize::try_from(length).map_err(|_| io::Error::last_os_error())?;
    // A full buffer can be a cut target.
    if length == target.len() {
        return Err(io::Error::from_raw_os_error(libc::ENAMETOOLONG));
    }
    target.truncate(length);
    Ok(Some((
        metadata.uid(),
        PathBuf::from(OsString::from_vec(target)),
    )))
}

#[cfg(test)]
mod tests;

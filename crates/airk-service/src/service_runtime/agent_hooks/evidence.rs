// SPDX-License-Identifier: Apache-2.0
//! Read and reverify bounded evidence through pinned worktree directory handles.

use super::budget::{ScanBudget, StopToken};
use airk_core::identity::Sha256Digest;
use airk_process::directory::{ObjectIdentity, OpenedDirectory, identity};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy)]
pub(super) struct ReadLimits {
    pub(super) files: usize,
    pub(super) file_bytes: u64,
    pub(super) total_bytes: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ReadFailure {
    Stopped,
    Limit,
    PerFile,
    Unusable,
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    identity: ObjectIdentity,
    size: u64,
    modified: SystemTime,
    changed: Option<(i64, i64)>,
}

impl Stamp {
    fn of(file: &File, track_changes: bool) -> io::Result<Self> {
        let meta = file.metadata()?;
        Ok(Self {
            identity: identity(file)?,
            size: meta.len(),
            modified: meta.modified()?,
            changed: track_changes.then(|| change_stamp(file)).transpose()?,
        })
    }
}

#[cfg(windows)]
fn change_stamp(file: &File) -> io::Result<(i64, i64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx,
    };
    let mut info = std::mem::MaybeUninit::<FILE_BASIC_INFO>::uninit();
    // The open handle and fixed-size output buffer remain live through the call.
    let success = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            info.as_mut_ptr().cast(),
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    // A successful FileBasicInfo query initializes the whole record.
    let time = unsafe { info.assume_init() }.ChangeTime;
    if time == 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok((time, 0))
}

#[cfg(unix)]
fn change_stamp(file: &File) -> io::Result<(i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok((metadata.ctime(), metadata.ctime_nsec()))
}

#[cfg(not(any(unix, windows)))]
fn change_stamp(_: &File) -> io::Result<(i64, i64)> {
    Err(io::ErrorKind::Unsupported.into())
}

#[derive(Clone, PartialEq, Eq)]
struct ReadStamp {
    file: Stamp,
    digest: [u8; 32],
}

/// Only a completed recheck of the named root and retained dependencies creates this proof.
pub(super) struct VerifiedEvidence {
    root: PathBuf,
    files: BTreeSet<String>,
}

impl VerifiedEvidence {
    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    pub(super) fn contains_file(&self, path: &str) -> bool {
        self.files.contains(path)
    }
}

/// Proof of rechecking an invocation's worktree and command directory.
pub(super) struct VerifiedInvocationRoot(());

#[derive(Clone)]
pub(super) struct Snapshot {
    identity: ObjectIdentity,
    track_changes: bool,
    dependencies: BTreeMap<String, Option<ReadStamp>>,
}

impl Snapshot {
    pub(super) fn same_file(&self, other: &Self, path: &str) -> bool {
        self.identity == other.identity
            && self
                .dependencies
                .get(path)
                .and_then(Option::as_ref)
                .is_some_and(|stamp| {
                    other.dependencies.get(path).and_then(Option::as_ref) == Some(stamp)
                })
    }

    pub(super) fn recheck(&self, root: &Path, scan: &ScanBudget<'_>) -> Option<VerifiedEvidence> {
        let mut evidence = Evidence::open(
            root,
            scan.token(),
            ReadLimits {
                files: 0,
                file_bytes: 0,
                total_bytes: 0,
            },
        )
        .ok()?;
        if evidence.root_identity().ok()? != self.identity {
            return None;
        }
        evidence.track_changes = self.track_changes;
        evidence.dependencies.clone_from(&self.dependencies);
        evidence.verify_cited_charged(root, scan)
    }
}

pub(super) fn valid_relative_path(path: &str) -> bool {
    path.len() <= 512
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}

pub(super) struct Evidence<'a> {
    root: OpenedDirectory,
    original: PathBuf,
    token: StopToken<'a>,
    limits: ReadLimits,
    bytes: u64,
    attempts: usize,
    track_changes: bool,
    dependencies: BTreeMap<String, Option<ReadStamp>>,
}

impl<'a> Evidence<'a> {
    pub(super) fn open(root: &Path, token: StopToken<'a>, limits: ReadLimits) -> io::Result<Self> {
        Ok(Self {
            root: OpenedDirectory::open(root)?,
            original: std::fs::canonicalize(root)?,
            token,
            limits,
            bytes: 0,
            attempts: 0,
            track_changes: false,
            dependencies: BTreeMap::new(),
        })
    }

    pub(super) fn open_for_rebuild(
        root: &Path,
        token: StopToken<'a>,
        limits: ReadLimits,
    ) -> io::Result<Self> {
        let mut evidence = Self::open(root, token, limits)?;
        evidence.track_changes = true;
        Ok(evidence)
    }

    pub(super) fn root(&self) -> &Path {
        &self.original
    }

    pub(super) fn root_identity(&self) -> io::Result<ObjectIdentity> {
        self.root.identity()
    }

    pub(super) fn snapshot(&self) -> Option<Snapshot> {
        Some(Snapshot {
            identity: self.root_identity().ok()?,
            track_changes: self.track_changes,
            dependencies: self.dependencies.clone(),
        })
    }

    pub(super) fn matches_root(&self, root: &Path) -> io::Result<bool> {
        Ok(OpenedDirectory::open(root)?.identity()? == self.root_identity()?)
    }

    fn open_directory_from(
        &self,
        root: &OpenedDirectory,
        relative: &Path,
    ) -> Option<OpenedDirectory> {
        let mut dir = root.clone();
        for (index, part) in relative.components().enumerate() {
            self.token.checkpoint().ok()?;
            let std::path::Component::Normal(name) = part else {
                return None;
            };
            if index == 64 {
                return None;
            }
            dir = dir.open_child(name).ok()?;
        }
        Some(dir)
    }

    pub(super) fn directory_identity(&self, relative: &Path) -> Option<ObjectIdentity> {
        self.open_directory_from(&self.root, relative)?
            .identity()
            .ok()
    }

    /// A21 cites invocation labels. It verifies directory identity and makes no file claims.
    pub(super) fn verify_invocation_root(
        &self,
        root: &Path,
        directory: &Path,
        expected: &ObjectIdentity,
    ) -> Option<VerifiedInvocationRoot> {
        self.token.checkpoint().ok()?;
        let relative = directory.strip_prefix(&self.original).ok()?;
        let fresh = OpenedDirectory::open(root).ok()?;
        if fresh.identity().ok()? != self.root.identity().ok()?
            || &self
                .open_directory_from(&fresh, relative)?
                .identity()
                .ok()?
                != expected
        {
            return None;
        }
        self.token.checkpoint().ok()?;
        Some(VerifiedInvocationRoot(()))
    }

    pub(super) fn token(&self) -> StopToken<'a> {
        self.token
    }

    fn open_from(root: &OpenedDirectory, path: &str) -> io::Result<File> {
        if !valid_relative_path(path) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut dir = root.clone();
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return dir.open_regular_file(OsStr::new(part));
            }
            dir = dir.open_child(OsStr::new(part))?;
        }
        Err(io::ErrorKind::InvalidInput.into())
    }

    pub(super) fn same_file(&self, left: &str, right: &str) -> bool {
        self.token.checkpoint().is_ok()
            && Self::open_from(&self.root, left)
                .and_then(|file| identity(&file))
                .is_ok_and(|left| {
                    Self::open_from(&self.root, right)
                        .and_then(|file| identity(&file))
                        .is_ok_and(|right| right == left)
                })
    }

    /// Resolve a Windows path spelling to the on-disk indexed name. Confirm
    /// both spellings through the rooted, no-reparse file reader.
    pub(super) fn indexed_spelling(&self, path: &str) -> Option<String> {
        if !cfg!(windows) {
            return Some(path.to_owned());
        }
        let root = self.original.canonicalize().ok()?;
        let file = self.original.join(path).canonicalize().ok()?;
        let relative = file.strip_prefix(&root).ok()?.to_str()?.replace('\\', "/");
        (super::locate::same_path(path, &relative, true) && self.same_file(path, &relative))
            .then_some(relative)
    }

    /// Reads and retains every dependency, including absence. A repeated load must yield the same
    /// bytes and identity. Cases should cache parsed data within a resolution.
    pub(super) fn load(&mut self, path: &str) -> Result<Option<String>, ReadFailure> {
        self.load_inner(path, None)
    }

    /// Charge the bounded read before touching file bytes.
    pub(super) fn load_charged(
        &mut self,
        path: &str,
        scan: &ScanBudget<'_>,
    ) -> Result<Option<String>, ReadFailure> {
        self.load_inner(path, Some(scan))
    }

    pub(super) fn revision(&self, path: &str) -> Option<Sha256Digest> {
        Some(Sha256Digest::from_bytes(
            self.dependencies.get(path)?.as_ref()?.digest,
        ))
    }

    fn load_inner(
        &mut self,
        path: &str,
        scan: Option<&ScanBudget<'_>>,
    ) -> Result<Option<String>, ReadFailure> {
        self.token.checkpoint().map_err(|_| ReadFailure::Stopped)?;
        if self.attempts >= self.limits.files {
            return Err(ReadFailure::Limit);
        }
        self.attempts += 1;
        let (text, stamp) = match Self::open_from(&self.root, path) {
            Ok(file) => {
                let before =
                    Stamp::of(&file, self.track_changes).map_err(|_| ReadFailure::Unusable)?;
                if before.size > self.limits.file_bytes {
                    return Err(ReadFailure::PerFile);
                }
                let remaining = self.limits.total_bytes.saturating_sub(self.bytes);
                if before.size > remaining {
                    return Err(ReadFailure::Limit);
                }
                if let Some(scan) = scan {
                    let charged = before
                        .size
                        .checked_add(1)
                        .and_then(|size| usize::try_from(size).ok())
                        .ok_or(ReadFailure::Limit)?;
                    scan.charge_bytes(charged)
                        .map_err(|_| ReadFailure::Stopped)?;
                }
                let (read, bytes) = read_bounded(&file, before.size);
                self.bytes = self.bytes.saturating_add(read);
                self.token.checkpoint().map_err(|_| ReadFailure::Stopped)?;
                if Stamp::of(&file, self.track_changes).ok().as_ref() != Some(&before) {
                    return Err(ReadFailure::Unusable);
                }
                let bytes = bytes
                    .filter(|value| value.len() as u64 == before.size)
                    .ok_or(ReadFailure::Unusable)?;
                let digest = Sha256::digest(&bytes).into();
                let text = String::from_utf8(bytes).map_err(|_| ReadFailure::Unusable)?;
                (
                    Some(text),
                    Some(ReadStamp {
                        file: before,
                        digest,
                    }),
                )
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (None, None),
            Err(_) => return Err(ReadFailure::Unusable),
        };
        if self.dependencies.get(path).is_some_and(|old| old != &stamp) {
            return Err(ReadFailure::Unusable);
        }
        self.dependencies.insert(path.to_owned(), stamp);
        Ok(text)
    }

    /// Reopen the worktree and every dependency immediately before handing the fact to admission.
    /// Verification reads no more bytes than the initial read pass.
    pub(super) fn verify_cited(&self, root: &Path) -> Option<VerifiedEvidence> {
        self.verify_cited_inner(root, None)
    }

    /// Account for every dependency, including those loaded before this resolution stage.
    pub(super) fn verify_cited_charged(
        &self,
        root: &Path,
        scan: &ScanBudget<'_>,
    ) -> Option<VerifiedEvidence> {
        self.verify_cited_inner(root, Some(scan))
    }

    fn verify_cited_inner(
        &self,
        root: &Path,
        scan: Option<&ScanBudget<'_>>,
    ) -> Option<VerifiedEvidence> {
        self.token.checkpoint().ok()?;
        if let Some(scan) = scan {
            scan.checkpoint().ok()?;
        }
        if self.dependencies.is_empty() {
            return None;
        }
        let fresh = OpenedDirectory::open(root).ok()?;
        if fresh.identity().ok()? != self.root.identity().ok()? {
            return None;
        }
        for (path, expected) in &self.dependencies {
            self.token.checkpoint().ok()?;
            if let Some(scan) = scan {
                scan.charge_matches(1).ok()?;
                if let Some(expected) = expected {
                    let bytes = usize::try_from(expected.file.size.checked_add(1)?).ok()?;
                    scan.charge_bytes(bytes).ok()?;
                }
            }
            match (Self::open_from(&fresh, path), expected) {
                (Err(error), None) if error.kind() == io::ErrorKind::NotFound => (),
                (Ok(file), Some(expected)) => {
                    if Stamp::of(&file, self.track_changes).ok()? != expected.file {
                        return None;
                    }
                    let (_, bytes) = read_bounded(&file, expected.file.size);
                    let bytes = bytes.filter(|value| value.len() as u64 == expected.file.size)?;
                    let digest: [u8; 32] = Sha256::digest(bytes).into();
                    if digest != expected.digest
                        || Stamp::of(&file, self.track_changes).ok()? != expected.file
                    {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        self.token.checkpoint().ok()?;
        if let Some(scan) = scan {
            scan.checkpoint().ok()?;
        }
        let canonical = std::fs::canonicalize(root).ok()?;
        if OpenedDirectory::open(&canonical).ok()?.identity().ok()? != self.root.identity().ok()? {
            return None;
        }
        let files = self
            .dependencies
            .iter()
            .filter(|(_, stamp)| stamp.is_some())
            .map(|(path, _)| path.clone())
            .collect();
        Some(VerifiedEvidence {
            root: canonical,
            files,
        })
    }
}

/// At most `limit` bytes of `source`, or `None` when it holds more (a file that grew after its
/// preflight) or fails. The buffer is sized from the limit, never from a length the file reports;
/// at most `limit + 1` bytes are read. Also returns how many bytes were read.
pub(super) fn read_bounded(source: impl Read, limit: u64) -> (u64, Option<Vec<u8>>) {
    let mut bytes = Vec::with_capacity(usize::try_from(limit.min(64 * 1024)).unwrap_or(0));
    let outcome = source.take(limit.saturating_add(1)).read_to_end(&mut bytes);
    let read = bytes.len() as u64;
    if outcome.is_err() || read > limit {
        return (read, None);
    }
    (read, Some(bytes))
}

#[cfg(test)]
mod tests;

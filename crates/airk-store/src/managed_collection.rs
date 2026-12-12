// SPDX-License-Identifier: Apache-2.0
//! Explicit managed layout parsing; replacement incarnations keep a logical owner.
use anyhow::{Context, Result, ensure};
use std::path::Path;

pub(crate) struct ManagedPath<'a> {
    pub root: &'a Path,
    pub logical: &'a Path,
    pub namespace: &'a str,
    pub collection: &'a str,
    pub slot: Option<&'a str>,
}

pub(crate) fn validate_ancestors(directory: &Path) -> Result<()> {
    let managed = ManagedPath::parse(directory)?;
    for path in directory
        .ancestors()
        .take_while(|path| *path != managed.root)
    {
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        ensure!(
            metadata.is_dir() && !metadata.file_type().is_symlink(),
            "linked managed collection ancestry"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "redirected managed collection ancestry"
            );
        }
    }
    Ok(())
}

pub(crate) fn reject_file_aliases(path: &Path, metadata: &std::fs::Metadata) -> Result<()> {
    require_regular_leaf(metadata)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        require_single_link(path, metadata.nlink())?;
    }
    #[cfg(windows)]
    reject_opened_file_aliases(path, &open_nofollow(path, false)?)?;
    Ok(())
}

fn require_regular_leaf(metadata: &std::fs::Metadata) -> Result<()> {
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink(),
        "invalid managed file"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "redirected managed file"
        );
    }
    Ok(())
}

fn require_single_link(path: &Path, links: u64) -> Result<()> {
    ensure!(
        links == 1,
        "hard-linked managed file (links={links}, path={})",
        path.display()
    );
    Ok(())
}

fn reject_opened_file_aliases(path: &Path, file: &std::fs::File) -> Result<()> {
    let metadata = file.metadata()?;
    require_regular_leaf(&metadata)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        require_single_link(path, metadata.nlink())
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut information = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: the owned file handle and correctly sized output live through
        // the native call. No file content is read by this observation.
        ensure!(
            unsafe {
                GetFileInformationByHandle(file.as_raw_handle().cast(), information.as_mut_ptr())
            } != 0,
            "managed file identity inspection failed"
        );
        let information = unsafe { information.assume_init() };
        require_single_link(path, u64::from(information.nNumberOfLinks))
    }
}

fn open_nofollow(path: &Path, write: bool) -> Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(write);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    Ok(options.open(path)?)
}

/// Authenticate the exact open file. Reads and appends must retain this handle.
pub(crate) fn open_owned_unaliased(path: &Path, write: bool) -> Result<std::fs::File> {
    require_regular_leaf(&std::fs::symlink_metadata(path)?)?;
    let file = open_nofollow(path, write)?;
    reject_opened_file_aliases(path, &file)?;
    crate::private_storage::require_file_owner(&file)?;
    Ok(file)
}

impl<'a> ManagedPath<'a> {
    pub fn parse(directory: &'a Path) -> Result<Self> {
        let parent = directory
            .parent()
            .context("managed directory parent missing")?;
        let (logical, slot) = if parent
            .file_name()
            .is_some_and(|name| name == "incarnations")
        {
            let slot = directory
                .file_name()
                .and_then(|name| name.to_str())
                .context("invalid incarnation directory")?;
            ensure!(
                slot.len() == 32
                    && slot
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                "invalid incarnation directory identity"
            );
            (
                parent.parent().context("logical collection missing")?,
                Some(slot),
            )
        } else {
            (directory, None)
        };
        let namespace_path = logical.parent().context("collection namespace missing")?;
        let namespace = namespace_path
            .file_name()
            .and_then(|name| name.to_str())
            .context("invalid collection namespace")?;
        ensure!(
            matches!(namespace, "collections-1.2" | "collections-1.4")
                && (slot.is_none() || namespace == "collections-1.4"),
            "unsupported managed collection namespace"
        );
        let collection = logical
            .file_name()
            .and_then(|name| name.to_str())
            .context("invalid logical collection")?;
        crate::validate_collection(collection)?;
        Ok(Self {
            root: namespace_path
                .parent()
                .context("managed data root missing")?,
            logical,
            namespace,
            collection,
            slot,
        })
    }
}

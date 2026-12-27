// SPDX-License-Identifier: Apache-2.0
//! Existing-only SQLite rollback under actual native exclusion, with private preview.
use super::*;
use std::io::Seek;

pub(super) struct CapturedFile {
    file: fs::File,
    path: PathBuf,
    identity: (u64, u64),
    pub(super) bytes: Vec<u8>,
}
impl CapturedFile {
    pub(super) fn open(path: PathBuf, limit: u64) -> Result<Self> {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(0x00200000).share_mode(7);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW);
        }
        let file = options
            .open(&path)
            .map_err(|error| live_wal::sharing(error.into()))?;
        crate::private_storage::require_file_owner(&file)?;
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() <= limit,
            "invalid stopped registry recovery input"
        );
        crate::managed_collection::reject_file_aliases(&path, &metadata)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "redirected stopped registry input"
            );
        }
        let identity = file_identity(&file)?;
        let mut bytes = Vec::new();
        (&file).take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= limit,
            "stopped registry input grew beyond bound"
        );
        Ok(Self {
            file,
            path,
            identity,
            bytes,
        })
    }
    pub(super) fn unchanged(&mut self) -> Result<()> {
        let mut current = Self::open(self.path.clone(), self.bytes.len() as u64)?;
        ensure!(
            current.identity == self.identity && current.bytes == self.bytes,
            "stopped registry recovery input changed"
        );
        current.file.rewind()?;
        self.file.rewind()?;
        let mut held_bytes = Vec::new();
        (&self.file)
            .take(self.bytes.len() as u64 + 1)
            .read_to_end(&mut held_bytes)?;
        ensure!(
            held_bytes == self.bytes,
            "held stopped registry recovery bytes changed"
        );
        Ok(())
    }
}
#[cfg(unix)]
fn file_identity(file: &fs::File) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}
#[cfg(windows)]
fn file_identity(file: &fs::File) -> Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: file owns its live handle; info is a correctly sized output slot.
    ensure!(
        unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), info.as_mut_ptr()) } != 0,
        "stopped registry identity unavailable"
    );
    // SAFETY: GetFileInformationByHandle succeeded and initialized the output.
    let info = unsafe { info.assume_init() };
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

impl ServiceRegistry {
    /// Observe the existing journal mode before taking a stopped-owner lease.
    /// Refuse an incomplete file set even when the database leaf is missing.
    pub fn has_live_wal(root: &Path) -> Result<bool> {
        let database = root.join(live_wal::DATABASE);
        match fs::symlink_metadata(&database) {
            Ok(_) => Ok(live_wal::mode(&database)? == live_wal::Mode::Wal),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                for name in [live_wal::LOG, live_wal::SHARED] {
                    match fs::symlink_metadata(root.join(name)) {
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.into()),
                        Ok(_) => anyhow::bail!(live_wal::RegistryWalRefusal::RecoveryRequired),
                    }
                }
                Ok(false)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Settle an owned WAL before startup, replacement or retirement. The
    /// caller excludes the earlier service image and retains the native lease.
    pub fn recover_wal_after_stop(lease: &super::super::ServiceLease) -> Result<()> {
        let root = lease.root();
        if Self::has_live_wal(root)? {
            Self::recover_wal(root, retained_namespace(root)?)?;
        }
        Ok(())
    }

    /// Observe a stopped WAL catalog through the same authenticated private
    /// preview as recovery. This leaves the original registry files intact and
    /// creates and removes a private `.registry-wal-preview-*` directory in the
    /// control root. A DELETE-mode registry has no WAL state to observe.
    pub(super) fn stopped_wal_catalog_state(
        lease: &super::super::ServiceLease,
    ) -> Result<Option<catalog::CatalogState>> {
        let root = lease.root();
        if !Self::has_live_wal(root)? {
            return Ok(None);
        }
        Self::with_validated_wal_preview(root, retained_namespace(root)?, |registry, _| {
            Ok(Some(
                registry
                    .catalog_state()?
                    .context("completed genesis catalog missing")?,
            ))
        })
    }

    fn with_validated_wal_preview<T>(
        root: &Path,
        namespace: Incarnation,
        action: impl FnOnce(&Self, std::time::Instant) -> Result<T>,
    ) -> Result<T> {
        let mode = live_wal::Mode::Wal;
        live_wal::inspect(root, mode, true, true)?;
        let mut database = CapturedFile::open(root.join(live_wal::DATABASE), MAX_DATABASE_BYTES)?;
        let mut log = CapturedFile::open(root.join(live_wal::LOG), live_wal::MAX_LOG_BYTES)?;
        catalog::wal::validate_stopped_log(&log.bytes)?;
        let preview = tempfile::Builder::new()
            .prefix(".registry-wal-preview-")
            .tempdir_in(root)?;
        let probe = preview.path().join(live_wal::DATABASE);
        fs::write(&probe, &database.bytes)?;
        fs::write(preview.path().join(live_wal::LOG), &log.bytes)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let _busy = scope::busy_scope(Some(deadline), None);
        let connection = live_wal::open(&probe, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE, mode)?;
        let registry = Self::validate_existing_connection(
            root.to_path_buf(),
            connection,
            namespace,
            None,
            Some(deadline),
        )?;
        registry
            .connection
            .progress_handler(1024, Some(move || std::time::Instant::now() >= deadline))?;
        catalog::registry_rows::integrity(&registry.connection)?;
        database.unchanged()?;
        log.unchanged()?;
        ensure!(
            retained_namespace(root)? == namespace,
            "stopped registry owner changed during WAL preview"
        );
        action(&registry, deadline)
    }

    fn recover_wal(root: &Path, namespace: Incarnation) -> Result<()> {
        Self::with_validated_wal_preview(root, namespace, |_, deadline| {
            let database = root.join(live_wal::DATABASE);
            let connection = live_wal::open(
                &database,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
                live_wal::Mode::Wal,
            )?;
            let registry = Self::validate_existing_connection(
                root.to_path_buf(),
                connection,
                namespace,
                Some(ExistingWrite::StoppedRecovery(namespace)),
                Some(deadline),
            )?;
            registry
                .connection
                .execute_batch("PRAGMA synchronous=FULL;")?;
            let busy: i64 =
                registry
                    .connection
                    .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
            ensure!(busy == 0, live_wal::RegistryWalRefusal::RecoveryRequired);
            validate_stopped_registry_files(&database)
        })
    }

    /// The caller retains process/image exclusion and this exact native lease.
    /// SQLite rollback is previewed on private copies before touching the original.
    /// No write handle, initialization, migration or lifecycle authority escapes.
    pub fn recover_existing_after_stop(
        lease: &super::super::ServiceLease,
        expected_namespace: Incarnation,
    ) -> Result<()> {
        let root = lease.root();
        let wal = Self::has_live_wal(root)?;
        ensure!(
            retained_namespace(root)? == expected_namespace,
            "stopped registry recovery namespace changed"
        );
        if wal {
            return Self::recover_wal(root, expected_namespace);
        }
        let journal_path = root.join("service-1.4.sqlite3-journal");
        match fs::symlink_metadata(&journal_path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                drop(Self::open_saved(root)?);
                return Ok(());
            }
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        let mut database =
            CapturedFile::open(root.join("service-1.4.sqlite3"), MAX_DATABASE_BYTES)?;
        let mut journal = CapturedFile::open(journal_path, MAX_DATABASE_BYTES * 2)?;
        // The existing private native root supplies this temporary child's ACL.
        // It is diagnostic scratch, never a registry owner or persisted contract.
        let preview = tempfile::Builder::new()
            .prefix(".registry-rollback-preview-")
            .tempdir_in(root)?;
        let preview_database = preview.path().join("service-1.4.sqlite3");
        fs::write(&preview_database, &database.bytes)?;
        fs::write(
            preview.path().join("service-1.4.sqlite3-journal"),
            &journal.bytes,
        )?;
        let connection = Connection::open_with_flags(
            &preview_database,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        drop(Self::validate_existing_connection(
            root.to_path_buf(),
            connection,
            expected_namespace,
            Some(ExistingWrite::StoppedRecovery(expected_namespace)),
            None,
        )?);
        database.unchanged()?;
        journal.unchanged()?;
        ensure!(
            retained_namespace(root)? == expected_namespace,
            "stopped registry owner changed during preview"
        );
        // The native lease excludes all compliant registry writers throughout.
        // SQLite alone rolls back the same exact original journal/database pair.
        drop(Self::open_existing(
            root,
            None,
            Some(ExistingWrite::StoppedRecovery(expected_namespace)),
        )?);
        Ok(())
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Live registry journal policy. Predecessor adoption has a separate WAL inspector.
use super::*;
use rusqlite::{OpenFlags, config::DbConfig};

pub(super) const DATABASE: &str = "service-1.4.sqlite3";
pub(super) const LOG: &str = "service-1.4.sqlite3-wal";
pub(super) const SHARED: &str = "service-1.4.sqlite3-shm";
pub(super) const MAX_LOG_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SHARED_BYTES: u64 = 1024 * 1024;
const FRAME_BYTES: u64 = 4096 + 24;
const WRITE_RESERVE: u64 = MAX_DATABASE_BYTES / 4096 * FRAME_BYTES + 32;
const WRITE_LIMIT: u64 = MAX_LOG_BYTES - WRITE_RESERVE;
const CHECKPOINT_PAGES: i64 = 256;
pub(super) const HEADER_BYTES: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Delete,
    Wal,
}

/// This diagnostic is shared by startup and saved reads. Windows retains its
/// original sharing/locking code in the error chain.
#[derive(Debug)]
pub enum RegistryWalRefusal {
    SharingViolation,
    RecoveryRequired,
    LocalVolumeRequired,
    TransitionFailed,
}

impl std::fmt::Display for RegistryWalRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let guidance = match self {
            Self::SharingViolation => {
                "close the program holding the AIRK registry file, then retry"
            }
            Self::RecoveryRequired => "open AIRK Service to recover the registry before retrying",
            Self::LocalVolumeRequired => "place AIRK Service state on a fixed local volume",
            Self::TransitionFailed => "close any other AIRK registry sessions, then retry startup",
        };
        write!(formatter, "{}: {guidance}", self.code())
    }
}

impl std::error::Error for RegistryWalRefusal {}

impl RegistryWalRefusal {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::SharingViolation => "registry_wal_sharing_violation",
            Self::RecoveryRequired => "registry_wal_recovery_required",
            Self::LocalVolumeRequired => "registry_wal_local_volume_required",
            Self::TransitionFailed => "registry_wal_transition_failed",
        }
    }
}

pub(super) fn sharing(error: anyhow::Error) -> anyhow::Error {
    if cfg!(windows)
        && error
            .chain()
            .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
            .any(|cause| matches!(cause.raw_os_error(), Some(32 | 33)))
    {
        error.context(RegistryWalRefusal::SharingViolation)
    } else {
        error
    }
}

/// The journal mode from the file header. A registry of another AIRK format is
/// refused here: no statement runs, so SQLite neither recovers nor writes it.
pub(super) fn mode(path: &Path) -> Result<Mode> {
    #[cfg(windows)]
    let file = crate::managed_collection::open_owned_unaliased(path, false).map_err(sharing)?;
    #[cfg(windows)]
    let metadata = file.metadata()?;
    #[cfg(unix)]
    let metadata = owned_metadata(path, false)?;
    let mut header = [0; HEADER_BYTES];
    if metadata.len() < header.len() as u64 {
        return Ok(Mode::Delete);
    }
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    read_header(&connection, &mut header)?;
    require_format(&header)?;
    let mode = if &header[..16] == b"SQLite format 3\0" && header[18..20].contains(&2) {
        ensure!(header[18..20] == [2, 2], "invalid registry journal format");
        #[cfg(windows)]
        require_local_volume(&file)?;
        #[cfg(unix)]
        require_local_volume(path)?;
        Mode::Wal
    } else {
        Mode::Delete
    };
    Ok(mode)
}

/// SQLite's documented header offsets: user_version at 60, application_id at 68.
pub(super) fn require_format(header: &[u8; HEADER_BYTES]) -> Result<()> {
    let field = |at: usize| {
        i64::from(i32::from_be_bytes([
            header[at],
            header[at + 1],
            header[at + 2],
            header[at + 3],
        ]))
    };
    let (found, application) = (field(60), field(68));
    if &header[..16] != b"SQLite format 3\0" || (application == 0 && found == 0) {
        // Damaged files and an interrupted first initialization keep the
        // diagnosis of the open that follows.
        return Ok(());
    }
    ensure!(
        application == APPLICATION,
        "unsupported service registry format"
    );
    ensure!(
        found == i64::from(airk_core::index_catalog::REGISTRY_SCHEMA),
        catalog::RegistrySchemaUnsupported { found }
    );
    Ok(())
}

fn main_file(connection: &Connection) -> Result<*mut rusqlite::ffi::sqlite3_file> {
    use rusqlite::ffi;
    let mut file = std::ptr::null_mut::<ffi::sqlite3_file>();
    // Read via the SQLite VFS handle. Closing an unrelated POSIX file
    // descriptor to the database can drop this process's SQLite locks.
    // SAFETY: the live connection owns main's VFS file during the call.
    let status = unsafe {
        ffi::sqlite3_file_control(
            connection.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_FILE_POINTER,
            (&mut file as *mut *mut ffi::sqlite3_file).cast(),
        )
    };
    ensure!(
        status == ffi::SQLITE_OK && !file.is_null(),
        "registry SQLite file pointer unavailable"
    );
    Ok(file)
}

pub(super) fn read_header(connection: &Connection, header: &mut [u8; HEADER_BYTES]) -> Result<()> {
    read_main(connection, header)
}

/// Read the bounded stopped database through the same VFS handle as its lock.
pub(super) fn read_main(connection: &Connection, bytes: &mut [u8]) -> Result<()> {
    let file = main_file(connection)?;
    // SAFETY: the VFS file and its methods remain live until connection close.
    let read = unsafe { (*(*file).pMethods).xRead }.context("registry SQLite read unavailable")?;
    let len = i32::try_from(bytes.len())?;
    // SAFETY: bytes provides len writable bytes at the given pointer.
    sqlite_result(unsafe { read(file, bytes.as_mut_ptr().cast(), len, 0) })
}

/// Pin main in shared mode and refuse an existing writer before reading the
/// header, without talking to the WAL shared memory or running recovery.
pub(super) fn lock_for_diagnosis(connection: &Connection) -> Result<()> {
    use rusqlite::ffi;
    let file = main_file(connection)?;
    // SAFETY: the connection owns the live file and method table.
    let methods = unsafe { &*(*file).pMethods };
    let lock = methods.xLock.context("registry SQLite lock unavailable")?;
    let reserved = methods
        .xCheckReservedLock
        .context("registry SQLite reserved lock unavailable")?;
    // SAFETY: file is live. The VFS releases SHARED when its file closes.
    sqlite_result(unsafe { lock(file, ffi::SQLITE_LOCK_SHARED) })?;
    let mut held = 0;
    // SAFETY: held is an initialized writable integer and file is live.
    sqlite_result(unsafe { reserved(file, &mut held) })?;
    ensure!(
        held == 0,
        rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_BUSY), None)
    );
    Ok(())
}

fn sqlite_result(status: i32) -> Result<()> {
    use rusqlite::ffi;
    ensure!(
        status == ffi::SQLITE_OK,
        rusqlite::Error::SqliteFailure(ffi::Error::new(status), None)
    );
    Ok(())
}

pub(super) fn require_local_volume(
    #[cfg(windows)] file: &fs::File,
    #[cfg(unix)] file: &Path,
) -> Result<()> {
    ensure!(
        crate::private_storage::local_registry_volume(file)?,
        RegistryWalRefusal::LocalVolumeRequired
    );
    Ok(())
}

pub(super) fn owned_metadata(path: &Path, write: bool) -> Result<fs::Metadata> {
    #[cfg(windows)]
    return Ok(crate::managed_collection::open_owned_unaliased(path, write)
        .map_err(sharing)?
        .metadata()?);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = write;
        let metadata = fs::symlink_metadata(path)?;
        crate::managed_collection::reject_file_aliases(path, &metadata)?;
        // SAFETY: geteuid only reads the effective identity.
        ensure!(
            metadata.uid() == unsafe { libc::geteuid() },
            "registry file has a foreign owner"
        );
        Ok(metadata)
    }
}

fn sidecar(root: &Path, name: &str, limit: u64, write: bool) -> Result<Option<fs::Metadata>> {
    let path = root.join(name);
    match owned_metadata(&path, write) {
        Ok(metadata) => {
            ensure!(
                metadata.len() <= limit,
                "registry SQLite sidecar exceeds bound"
            );
            Ok(Some(metadata))
        }
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|cause| cause.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Every ordinary reader and writer checks the actual owned leaves before
/// SQLite opens them. A missing required leaf must never trigger a saved write.
pub(super) fn inspect(root: &Path, mode: Mode, write: bool, startup: bool) -> Result<()> {
    let log = sidecar(root, LOG, MAX_LOG_BYTES, write)?;
    let shared = sidecar(root, SHARED, MAX_SHARED_BYTES, write)?;
    match mode {
        Mode::Delete => {
            // Zero-byte files can exist between preparation and the owned mode
            // switch. DELETE readers ignore those files and never touch them.
            for metadata in [log, shared].into_iter().flatten() {
                ensure!(
                    (startup || !write) && metadata.len() == 0,
                    "unexpected service registry overlay"
                );
            }
        }
        Mode::Wal => {
            ensure!(log.is_some(), RegistryWalRefusal::RecoveryRequired);
            ensure!(
                shared.is_some() || startup,
                RegistryWalRefusal::RecoveryRequired
            );
            ensure!(
                !root.join("service-1.4.sqlite3-journal").try_exists()?,
                RegistryWalRefusal::RecoveryRequired
            );
        }
    }
    Ok(())
}

pub(super) fn open(path: &Path, flags: OpenFlags, mode: Mode) -> Result<Connection> {
    let connection = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .map_err(|error| sharing(error.into()))?;
    if mode == Mode::Wal {
        persist(&connection)?;
    } else if flags.contains(OpenFlags::SQLITE_OPEN_READ_ONLY) {
        // A saved open may straddle the one-way transition.
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    }
    Ok(connection)
}

fn persist(connection: &Connection) -> Result<()> {
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    let mut keep = 1i32;
    // SAFETY: the main database and output pointer are valid for this call.
    let result = unsafe {
        rusqlite::ffi::sqlite3_file_control(
            connection.handle(),
            c"main".as_ptr(),
            rusqlite::ffi::SQLITE_FCNTL_PERSIST_WAL,
            (&mut keep as *mut i32).cast(),
        )
    };
    ensure!(
        result == rusqlite::ffi::SQLITE_OK,
        "cannot retain owned registry WAL ({result})"
    );
    Ok(())
}

pub(super) fn configure_writer(connection: &Connection, root: &Path) -> Result<()> {
    connection.execute_batch(
        "PRAGMA synchronous=FULL;
         PRAGMA max_page_count=8192;
         PRAGMA cache_spill=OFF;
         PRAGMA journal_size_limit=4194304;",
    )?;
    connection.pragma_update(None, "wal_autocheckpoint", CHECKPOINT_PAGES)?;
    enforce_growth(connection, root.join(LOG), WRITE_LIMIT)
}

fn enforce_growth(connection: &Connection, path: PathBuf, limit: u64) -> Result<()> {
    // SQLite invokes this under writer exclusion before commit. Spilling is
    // disabled so each dirty page contributes at most one frame to this commit.
    connection.commit_hook(Some(move || {
        owned_metadata(&path, false).map_or(true, |metadata| metadata.len() > limit)
    }))?;
    Ok(())
}

/// Only an admitted service prepares the two exact leaves and switches mode.
/// Preparing an empty WAL first makes a crash before the first WAL transaction
/// distinguishable from a missing authoritative file on a previously used root.
pub(super) fn start(connection: &Connection, root: &Path, mode: Mode) -> Result<()> {
    if mode == Mode::Delete {
        let database = root.join(DATABASE);
        #[cfg(windows)]
        let database =
            crate::managed_collection::open_owned_unaliased(&database, false).map_err(sharing)?;
        require_local_volume(&database)?;
        for name in [LOG, SHARED] {
            if sidecar(root, name, MAX_SHARED_BYTES, true)?.is_none() {
                let mut options = fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let file = options
                    .open(root.join(name))
                    .map_err(|error| sharing(error.into()))?;
                crate::private_storage::require_file_owner(&file)?;
                file.sync_all()?;
            }
        }
        crate::store_fs::sync_parent(root)?;
        persist(connection)?;
        let selected: String =
            connection.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
        ensure!(selected == "wal", "registry did not enter WAL mode");
    }
    // A real read takes the WAL read lock and initializes the shared index.
    connection.query_row("SELECT revision FROM service_meta WHERE id=1", [], |_| {
        Ok(())
    })?;
    inspect(root, Mode::Wal, true, false)?;
    configure_writer(connection, root)
}

/// Periodic pressure relief. A pinned reader is allowed to keep its snapshot;
/// do not spend a request's lock budget trying to force it to finish.
pub(super) fn relieve_pressure(connection: &Connection, root: &Path) -> Result<()> {
    relieve_pressure_at(connection, root, WRITE_LIMIT / 2)
}

fn relieve_pressure_at(connection: &Connection, root: &Path, bytes: u64) -> Result<()> {
    if owned_metadata(&root.join(LOG), false)?.len() < bytes {
        return Ok(());
    }
    let _busy = scope::busy_scope(Some(std::time::Instant::now()), None);
    let _: (i64, i64, i64) =
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    Ok(())
}

#[cfg(test)]
mod crash;
#[cfg(test)]
mod tests;

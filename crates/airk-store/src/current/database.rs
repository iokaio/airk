// SPDX-License-Identifier: Apache-2.0
//! The authoritative database is recoverable; private overlays may use OFF.
use super::CurrentScope;
use anyhow::{Context, Result, ensure};
use rusqlite::{
    Connection, OpenFlags,
    hooks::{AuthAction, AuthContext, Authorization},
};
use std::io::{Read, Write};
use std::{fs, path::Path, time::Duration};

#[cfg(test)]
mod recovery_tests;
#[cfg(all(test, windows))]
mod tests;

pub const DATABASE_VERSION: u32 = 126;
pub const PAGE_BYTES: u64 = 4096;
const APPLICATION_ID: i32 = 0x4149_524b;
pub const MAX_DATABASE_BYTES: u64 = 16 * 1024 * 1024 * 1024 * 1024;
pub const OWNER_FILE: &str = "current-owner.json";

/// The 1.2 current database has its own filename and never shares a collection
/// directory with the 1.1 snapshot/catalog layout. The caller must first reset
/// the old managed derived collection under its writer and reader gates.
pub(crate) fn reject_legacy_collection(directory: &Path) -> Result<()> {
    // `index.sqlite3` is the plain index of AIRK 1.9 (`crate::index`); the
    // 1.1.x layout is recognized by its snapshot and generation folders.
    for name in ["snapshot.json", "generations"] {
        ensure!(
            !directory.join(name).try_exists()?,
            "AIRK 1.1.x collection state is incompatible with 1.2.0; reset the managed collection and rebuild"
        );
    }
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Owner {
    version: u32,
    scope: CurrentScope,
    capacity: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query_projection_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    required_extraction_contract: Option<crate::service::collection::RequiredExtractionContract>,
}

/// Called only while CurrentWriter owns the matching writer and exclusive Gate.
/// Observe both actual capability headers; never create/upgrade ownership here.
pub(super) fn require_retained_contract(
    store: &crate::FileStore,
    scope: &CurrentScope,
) -> Result<()> {
    let owner = read_owner(store.directory())?;
    ensure!(
        owner.scope == *scope,
        "foreign retained-profile current owner"
    );
    ensure!(
        store.service_incarnation()? == Some(scope.incarnation),
        "retained-profile slot identity differs"
    );
    let stable = crate::service::collection::required_extraction_contract_for_scope(store, scope)?;
    ensure!(
        stable.map(u32::from) == Some(3)
            && owner.required_extraction_contract.map(u32::from) == Some(3),
        "selected retention requires native stable and current contract3 capabilities"
    );
    Ok(())
}

pub(crate) fn check_owner(directory: &Path, scope: &CurrentScope) -> Result<u64> {
    Ok(check_owner_with_projection(directory, scope)?.0)
}
pub(crate) fn check_owner_with_projection(
    directory: &Path,
    scope: &CurrentScope,
) -> Result<(u64, Option<u32>)> {
    let owner = read_owner(directory)?;
    ensure!(owner.scope == *scope, "foreign current ownership header");
    Ok((owner.capacity, owner.query_projection_version))
}

pub(crate) fn discover_scope(
    directory: &Path,
    root: &str,
    collection: &str,
) -> Result<CurrentScope> {
    let owner = read_owner(directory)?;
    ensure!(
        owner.scope.root == root && owner.scope.collection == collection,
        "foreign current ownership header"
    );
    Ok(owner.scope)
}

pub(crate) fn owned_scope(directory: &Path) -> Result<CurrentScope> {
    Ok(read_owner(directory)?.scope)
}

pub(super) fn obsolete_lexical_scope(directory: &Path) -> Result<Option<CurrentScope>> {
    if !directory.join(OWNER_FILE).try_exists()? {
        return Ok(None);
    }
    let owner = read_owner_any(directory)?;
    ensure!(
        matches!(
            owner.version,
            120 | 125 | DATABASE_VERSION | super::wal::VERSION
        ),
        "unrecognized collection format; refusing rebuild"
    );
    Ok((owner.version != super::wal::version(directory)).then_some(owner.scope))
}

fn read_owner(directory: &Path) -> Result<Owner> {
    let owner = read_owner_any(directory)?;
    validate_owned_owner(directory, owner)
}
fn validate_owned_owner(directory: &Path, owner: Owner) -> Result<Owner> {
    if let Some(incarnation) = crate::FileStore::new(directory).service_incarnation()? {
        ensure!(
            owner.scope.incarnation == incarnation,
            "current owner differs from managed incarnation directory"
        );
    }
    ensure!(
        owner.version == super::wal::version(directory),
        "incompatible collection format; run airk index --full (or Rebuild in the extension) to rebuild for SQLite FTS5 in 1.3.0"
    );
    Ok(owner)
}

pub(super) fn legacy_retirement_scope(directory: &Path) -> Result<CurrentScope> {
    let owner = read_owner_any(directory)?;
    ensure!(
        owner.version == DATABASE_VERSION,
        "legacy retirement requires a recognized 1.3 ownership header"
    );
    Ok(owner.scope)
}

fn read_owner_any(directory: &Path) -> Result<Owner> {
    let path = directory.join(OWNER_FILE);
    let metadata = fs::symlink_metadata(&path)
        .context("current ownership header missing; run airk index --full")?;
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() <= 65_536,
        "invalid current ownership header"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(65_537).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 65_536,
        "current ownership header exceeds bound"
    );
    parse_owner(&bytes)
}
fn parse_owner(bytes: &[u8]) -> Result<Owner> {
    let owner: Owner = serde_json::from_slice(bytes)?;
    validate_capacity(owner.capacity)?;
    ensure!(
        owner.query_projection_version.is_none_or(|version| (1
            ..=airk_core::storage_format::NATIVE_QUERY_PROJECTION_VERSION)
            .contains(&version)),
        "unsupported current query projection capability"
    );
    owner.scope.validate()?;
    ensure!(
        serde_json::to_vec(&owner)? == bytes,
        "foreign current ownership header"
    );
    Ok(owner)
}
pub(super) fn owned_scope_at(
    directory: &Path,
    pin: &crate::store_fs::SetupDirectory,
) -> Result<Option<CurrentScope>> {
    let bytes = match pin.read_file(std::ffi::OsStr::new(OWNER_FILE), 65_536) {
        Ok(bytes) => bytes,
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    Ok(Some(
        validate_owned_owner(directory, parse_owner(&bytes)?)?.scope,
    ))
}

/// Read the actual retained owner HANDLE; caller holds the exact writer/Gate.
pub(super) fn extraction_contract_bytes(
    directory: &Path,
    file: &mut std::fs::File,
    root: &str,
    collection: &str,
    contract: u32,
) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(65_537).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 65_536,
        "current ownership header exceeds bound"
    );
    let mut owner = validate_owned_owner(directory, parse_owner(&bytes)?)?;
    ensure!(
        owner.scope.root == root && owner.scope.collection == collection,
        "retained contract current scope differs from stable owner"
    );
    owner.required_extraction_contract =
        Some(crate::service::collection::RequiredExtractionContract::try_from(contract)?);
    let bytes = serde_json::to_vec(&owner)?;
    ensure!(
        bytes.len() <= 65_536,
        "current capability header exceeds bound"
    );
    Ok(bytes)
}

pub(crate) fn create_owner(directory: &Path, scope: &CurrentScope, capacity: u64) -> Result<()> {
    if let Some(incarnation) = crate::FileStore::new(directory).service_incarnation()? {
        ensure!(
            scope.incarnation == incarnation,
            "current scope differs from managed incarnation directory"
        );
    }
    if directory.join(OWNER_FILE).try_exists()? {
        ensure!(
            check_owner(directory, scope)? == capacity,
            "current database capacity differs from captured owner"
        );
        admit_query_projections(directory, scope)?;
        return Ok(());
    }
    let bytes = serde_json::to_vec(&Owner {
        version: super::wal::version(directory),
        scope: scope.clone(),
        capacity,
        query_projection_version: Some(airk_core::storage_format::NATIVE_QUERY_PROJECTION_VERSION),
        required_extraction_contract:
            crate::service::collection::required_extraction_contract_for_store(
                &crate::FileStore::new(directory),
            )?,
    })?;
    ensure!(
        bytes.len() <= 65_536,
        "current ownership header exceeds bound"
    );
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(&bytes)?;
    crate::durability::persist_synced(file, &directory.join(OWNER_FILE))
}

/// The exclusive collection writer calls this only after reserving an allowance
/// for the larger limit. The new owner bound is durable before SQLite may use it.
pub(crate) fn grow_owner(
    directory: &Path,
    scope: &CurrentScope,
    previous: u64,
    next: u64,
) -> Result<()> {
    validate_capacity(next)?;
    ensure!(next > previous, "current database capacity must grow");
    ensure!(
        check_owner(directory, scope)? == previous,
        "current database capacity changed under writer"
    );
    let mut owner = read_owner(directory)?;
    owner.capacity = next; // retain the exact projection capability through resize
    let bytes = serde_json::to_vec(&owner)?;
    ensure!(
        bytes.len() <= 65_536,
        "current ownership header exceeds bound"
    );
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(&bytes)?;
    crate::durability::persist_synced(file, &directory.join(OWNER_FILE))
}

/// Caller owns the checked collection WriterLock. Publish before opening SQLite
/// for writes/recovery; a crash leaves a strict-readable old head, not coverage.
pub(crate) fn admit_query_projections(directory: &Path, scope: &CurrentScope) -> Result<()> {
    let mut owner = read_owner(directory)?;
    ensure!(owner.scope == *scope, "foreign current projection owner");
    if owner.query_projection_version
        == Some(airk_core::storage_format::NATIVE_QUERY_PROJECTION_VERSION)
    {
        return Ok(());
    }
    owner.query_projection_version =
        Some(airk_core::storage_format::NATIVE_QUERY_PROJECTION_VERSION);
    let bytes = serde_json::to_vec(&owner)?;
    ensure!(
        bytes.len() <= 65_536,
        "current ownership header exceeds bound"
    );
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(&bytes)?;
    crate::durability::persist_synced(file, &directory.join(OWNER_FILE))
}

pub(crate) fn validate_capacity(bytes: u64) -> Result<u64> {
    ensure!(
        (PAGE_BYTES * 16..=MAX_DATABASE_BYTES).contains(&bytes) && bytes.is_multiple_of(PAGE_BYTES),
        "invalid current database capacity"
    );
    Ok(bytes / PAGE_BYTES)
}

pub(crate) fn plain_database(path: &Path) -> Result<()> {
    if super::wal::enabled(path.parent().context("database parent missing")?) {
        let directory = path.parent().context("database parent missing")?;
        let owner = read_owner(directory)?;
        return super::wal::validate_files(directory, owner.capacity);
    }
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file()
            && !metadata.file_type().is_symlink()
            && metadata.len() <= MAX_DATABASE_BYTES,
        "invalid current database file"
    );
    for suffix in ["-journal", "-wal", "-shm"] {
        let sidecar = path.with_file_name(format!(
            "{}{}",
            path.file_name()
                .context("database name missing")?
                .to_string_lossy(),
            suffix
        ));
        if let Ok(metadata) = fs::symlink_metadata(sidecar) {
            ensure!(
                metadata.is_file() && !metadata.file_type().is_symlink(),
                "invalid current database sidecar"
            );
            ensure!(
                suffix == "-journal",
                "current database uses unsupported WAL state; rebuild with airk index --full"
            );
        }
    }
    Ok(())
}

pub(crate) fn require_version(connection: &Connection) -> Result<()> {
    let version: u32 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let application: i32 = connection.pragma_query_value(None, "application_id", |r| r.get(0))?;
    ensure!(
        version
            == connection
                .path()
                .and_then(|path| Path::new(path).parent())
                .map_or(DATABASE_VERSION, super::wal::version)
            && application == APPLICATION_ID,
        "obsolete current index format; run airk index --full to rebuild for SQLite FTS5"
    );
    let page: i64 = connection.pragma_query_value(None, "page_size", |r| r.get(0))?;
    ensure!(
        u64::try_from(page)? == PAGE_BYTES,
        "unsupported current database page size"
    );
    Ok(())
}

#[cfg(test)]
pub(crate) fn open_reader(path: &Path) -> Result<Connection> {
    open_reader_budget(path, false)
}

/// How long a reader open waits for another connection's WAL-index recovery.
/// Recovery rebuilds the shared index from a bounded WAL and holds no
/// publication; it is not a writer the reader would queue behind.
const WAL_RECOVERY_WAIT: Duration = Duration::from_millis(500);
const WAL_RECOVERY_STEP: Duration = Duration::from_millis(5);

/// Opens a read-only connection and its snapshot. Readers otherwise reject
/// contention at once (`busy_timeout(0)`), but `SQLITE_BUSY_RECOVERY` means
/// only that another connection is rebuilding the WAL index this instant:
/// the open is repeated for at most `WAL_RECOVERY_WAIT`. Nothing of the
/// caller's work is repeated, since no snapshot existed yet. Every other
/// BUSY or LOCKED still returns at once and becomes `CurrentReadContention`.
pub(crate) fn open_reader_budget(path: &Path, legacy_budget: bool) -> Result<Connection> {
    with_wal_recovery(|| open_reader_once(path, legacy_budget))
}

pub(super) fn with_wal_recovery<T>(open: impl FnMut() -> Result<T>) -> Result<T> {
    let started = std::time::Instant::now();
    wait_out_wal_recovery(open, || started.elapsed(), std::thread::sleep)
}

/// The decision of `open_reader_budget`, with its clock and sleep injected.
fn wait_out_wal_recovery<T>(
    mut open: impl FnMut() -> Result<T>,
    elapsed: impl Fn() -> Duration,
    sleep: impl Fn(Duration),
) -> Result<T> {
    loop {
        match open() {
            Err(error) if wal_recovery_in_progress(&error) && elapsed() < WAL_RECOVERY_WAIT => {
                sleep(WAL_RECOVERY_STEP.min(WAL_RECOVERY_WAIT.saturating_sub(elapsed())));
            }
            result => return result,
        }
    }
}

fn wal_recovery_in_progress(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<rusqlite::Error>(),
        Some(rusqlite::Error::SqliteFailure(code, _))
            if code.extended_code == rusqlite::ffi::SQLITE_BUSY_RECOVERY
    )
}

fn open_reader_once(path: &Path, legacy_budget: bool) -> Result<Connection> {
    plain_database(path)?;
    let journal = path.with_file_name("current.sqlite3-journal");
    ensure!(
        !journal.try_exists()?,
        "current index requires writer recovery before reads"
    );
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let service = super::wal::enabled(path.parent().context("database parent missing")?);
    let mut connection = if service {
        let capacity = read_owner(path.parent().context("database parent missing")?)?.capacity;
        let vfs = if legacy_budget {
            super::wal::legacy_vfs()?
        } else {
            super::wal::vfs(capacity)?
        };
        Connection::open_with_flags_and_vfs(path, flags, vfs.as_str())?
    } else {
        Connection::open_with_flags(path, flags)?
    };
    if service {
        super::wal::retain_sidecars(&mut connection)?;
    }
    connection.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 64 << 20)?;
    connection.busy_timeout(Duration::ZERO)?;
    connection.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-4096; BEGIN;")?;
    require_version(&connection)?;
    Ok(connection)
}

pub(crate) fn open_writer(path: &Path, capacity: u64, create: bool) -> Result<Connection> {
    open_writer_mode(path, capacity, create, false)
}

pub(crate) fn open_bootstrap(path: &Path, capacity: u64) -> Result<(Connection, bool)> {
    let connection = open_writer_mode(path, capacity, false, true)?;
    let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok((connection, version == 0))
}

fn open_writer_mode(
    path: &Path,
    capacity: u64,
    create: bool,
    bootstrap: bool,
) -> Result<Connection> {
    super::admission::admit_open(|| {
        open_writer_mode_once(path, capacity, create, bootstrap)
            .map_err(super::admission::writer_open_error)
    })
}

fn open_writer_mode_once(
    path: &Path,
    capacity: u64,
    create: bool,
    bootstrap: bool,
) -> Result<Connection> {
    let pages = validate_capacity(capacity)?;
    if !create {
        plain_database(path)?;
    }
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let service = super::wal::enabled(path.parent().context("database parent missing")?);
    let mut connection = if service {
        Connection::open_with_flags_and_vfs(path, flags, super::wal::vfs(capacity)?.as_str())?
    } else {
        open_writer_connection(path, flags)?
    };
    if service {
        super::wal::retain_sidecars(&mut connection)?;
    }
    ensure!(
        !connection.is_readonly("main")?,
        "SQLite writer opened read-only"
    );
    connection.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 64 << 20)?;
    connection.busy_timeout(Duration::ZERO)?;
    if create {
        connection.pragma_update(None, "page_size", PAGE_BYTES as i64)?;
    } else {
        // SQLite hot-journal rollback may occur here. The caller already owns
        // writer + exclusive request gate and a durable recovery allowance.
        let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if bootstrap && version == 0 {
            let objects: i64 =
                connection.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
            ensure!(
                objects == 0,
                "bootstrap database contains an unrecognized schema"
            );
        } else {
            require_version(&connection)?;
        }
    }
    if service {
        connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA wal_autocheckpoint=256; PRAGMA journal_size_limit=0;")?;
    } else {
        connection.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=EXTRA;")?;
    }
    connection.execute_batch("PRAGMA locking_mode=NORMAL; PRAGMA auto_vacuum=NONE; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF; PRAGMA cache_size=-16384; PRAGMA cache_spill=ON; PRAGMA mmap_size=0;")?;
    let actual: i64 =
        connection.query_row(&format!("PRAGMA max_page_count={pages}"), [], |r| r.get(0))?;
    ensure!(
        u64::try_from(actual)? == pages,
        "current SQLite database exceeds admitted page capacity"
    );
    let journal = path.with_file_name("current.sqlite3-journal");
    if !create && journal.try_exists()? {
        // SQLite leaves cold (including zero-header) journals untouched when
        // opening a writer. Readers deliberately reject every journal. Write
        // the unchanged format version through SQLite's normal commit path to
        // retire it under the caller's exclusive gate and recovery allowance.
        // Bootstrap's zero version stays zero; no head or generation advances.
        let version: u32 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
        connection.pragma_update(None, "user_version", version)?;
        ensure!(
            !journal.try_exists()?,
            "SQLite did not retire the cold current rollback journal"
        );
    }
    Ok(connection)
}

fn open_writer_connection(path: &Path, flags: OpenFlags) -> Result<Connection> {
    #[cfg(windows)]
    {
        open_windows_writer_connection(path, flags, Duration::from_secs(5))
    }
    #[cfg(not(windows))]
    {
        let connection = Connection::open_with_flags(path, flags)?;
        ensure!(
            !connection.is_readonly("main")?,
            "SQLite writer opened read-only: {}",
            path.display()
        );
        Ok(connection)
    }
}

#[cfg(windows)]
fn open_windows_writer_connection(
    path: &Path,
    flags: OpenFlags,
    sharing_budget: Duration,
) -> Result<Connection> {
    let started = std::time::Instant::now();
    let mut delay = Duration::from_millis(25);
    let mut retried_after_native_access = false;
    loop {
        let connection = Connection::open_with_flags(path, flags)?;
        if !connection.is_readonly("main")? {
            return Ok(connection);
        }
        // SQLite can silently fall back from READ_WRITE to READ_ONLY when a
        // Windows handle denies shared write access. Release its connection
        // before probing so none of our database handles survive a retry wait.
        drop(connection);
        match fs::OpenOptions::new().read(true).write(true).open(path) {
            Ok(probe) => {
                drop(probe);
                // The conflicting handle may have closed between SQLite's
                // fallback and this probe. Permit only one immediate reopen.
                ensure!(
                    !retried_after_native_access,
                    "SQLite writer remained read-only after native write access was verified: {}",
                    path.display()
                );
                retried_after_native_access = true;
            }
            Err(error) if error.raw_os_error() == Some(32) => {
                let remaining = sharing_budget.saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    return Err(error).with_context(|| {
                        format!(
                            "SQLite writer read-only fallback: Windows sharing retry exhausted after {} ms: {}",
                            sharing_budget.as_millis(),
                            path.display()
                        )
                    });
                }
                // The caller retains its writer/request gates, but this helper
                // retains no SQLite or native database handles while waiting.
                std::thread::sleep(delay.min(remaining));
                delay = (delay * 2).min(Duration::from_millis(250));
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "SQLite writer opened read-only; native read/write open failed: {}",
                        path.display()
                    )
                });
            }
        }
    }
}

pub(crate) fn restrict(connection: &Connection) -> Result<()> {
    connection.authorizer(Some(|context: AuthContext<'_>| match context.action {
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Savepoint { .. }
        | AuthAction::CreateTrigger { .. }
        | AuthAction::CreateTempTrigger { .. }
        | AuthAction::CreateVtable { .. }
        | AuthAction::CreateTempTable { .. }
        | AuthAction::CreateTempIndex { .. }
        | AuthAction::CreateTempView { .. } => Authorization::Deny,
        AuthAction::Pragma {
            pragma_value: Some(_),
            ..
        } => Authorization::Deny,
        _ => Authorization::Allow,
    }))?;
    Ok(())
}

/// A worst-case rollback journal for this pinned pager, including an initial
/// header, a possible empty first spill, per-record headers and sector padding.
/// No savepoints/ATTACH/auto-vacuum or continuation after an error is permitted.
pub fn journal_bound(original_pages: u64, sector_bytes: u64) -> Result<u64> {
    ensure!(
        (32..=65_536).contains(&sector_bytes) && sector_bytes.is_power_of_two(),
        "invalid SQLite effective sector size"
    );
    original_pages
        .checked_mul(PAGE_BYTES + 8 + 2 * sector_bytes)
        .and_then(|n| n.checked_add(4 * sector_bytes))
        .context("current rollback journal capacity overflow")
}

/// The pointer never leaves this exclusive mutable borrow. This mirrors
/// sqlite3.c setSectorSize() in bundled SQLite 3.53.3, including PSOW handling.
pub(crate) fn effective_sector(connection: &mut Connection) -> Result<u64> {
    use rusqlite::ffi;
    let mut file: *mut ffi::sqlite3_file = std::ptr::null_mut();
    // SAFETY: connection owns the live handle; &mut excludes statements and
    // concurrent calls. FILE_POINTER writes exactly one sqlite3_file pointer.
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
        "SQLite database file inspection failed"
    );
    // SAFETY: a successful FILE_POINTER returns this connection's live file;
    // SQLite owns its method table until the connection closes. Neither pointer
    // is retained, mutated, freed, or made available to a caller.
    let (sector, properties) = unsafe {
        let methods = (*file)
            .pMethods
            .as_ref()
            .context("SQLite file methods missing")?;
        let sector = methods
            .xSectorSize
            .context("SQLite sector inspection unavailable")?;
        let properties = methods
            .xDeviceCharacteristics
            .context("SQLite device inspection unavailable")?;
        (sector(file), properties(file))
    };
    let effective = if properties & ffi::SQLITE_IOCAP_POWERSAFE_OVERWRITE != 0 || sector < 32 {
        512
    } else {
        sector.min(65_536) as u64
    };
    ensure!(
        effective.is_power_of_two(),
        "unsupported SQLite sector alignment"
    );
    Ok(effective)
}

pub(crate) fn allowance(connection: &mut Connection, capacity: u64) -> Result<u64> {
    validate_capacity(capacity)?;
    if connection
        .path()
        .and_then(|path| Path::new(path).parent())
        .is_some_and(super::wal::enabled)
    {
        // Main growth, checkpoint overlap and bounded sidecars already have a
        // durable lifetime allowance. Transaction metadata is separately bounded.
        return Ok(65536);
    }
    let pages: i64 = connection.pragma_query_value(None, "page_count", |r| r.get(0))?;
    let pages = u64::try_from(pages)?;
    let used = pages
        .checked_mul(PAGE_BYTES)
        .context("current database size overflow")?;
    let growth = capacity
        .checked_sub(used)
        .context("current database exceeds capacity")?;
    let journal = journal_bound(pages, effective_sector(connection)?)?;
    growth
        .checked_add(journal)
        .context("current write capacity overflow")
}

/// Main-file length excludes committed pages still in WAL. Admission must use
/// SQLite's logical image, including those pages, rather than checkpoint timing.
pub(crate) fn logical_bytes(connection: &Connection) -> Result<u64> {
    let pages: i64 = connection.pragma_query_value(None, "page_count", |row| row.get(0))?;
    u64::try_from(pages)?
        .checked_mul(PAGE_BYTES)
        .context("current database size overflow")
}

/// Bound crash recovery before SQLite is allowed to read a hot journal. The
/// owner header and durable grant are checked by the caller before this probe.
pub(crate) fn recovery_bound(path: &Path, capacity: u64, allowance: u64) -> Result<()> {
    plain_database(path)?;
    ensure!(
        fs::metadata(path)?.len() <= capacity,
        "current database exceeds recovery capacity"
    );
    let journal = path.with_file_name("current.sqlite3-journal");
    let Ok(metadata) = fs::symlink_metadata(&journal) else {
        return Ok(());
    };
    ensure!(
        metadata.len() <= allowance,
        "current rollback journal exceeds durable allowance"
    );
    ensure!(
        metadata.len() <= journal_bound(capacity / PAGE_BYTES, 65_536)?,
        "current rollback journal exceeds admitted recovery bound"
    );
    if metadata.len() >= 28 {
        let mut header = [0u8; 28];
        fs::File::open(journal)?.read_exact(&mut header)?;
        // A zero magic is an uncommitted/cold header. SQLite decides whether it
        // is hot; we still bounded its entire file above.
        if header[..8] == [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7] {
            let original = u32::from_be_bytes(header[16..20].try_into()?) as u64;
            let sector = u32::from_be_bytes(header[20..24].try_into()?) as u64;
            let page = u32::from_be_bytes(header[24..28].try_into()?) as u64;
            ensure!(
                page == PAGE_BYTES
                    && original <= capacity / PAGE_BYTES
                    && metadata.len() <= journal_bound(original, sector)?,
                "current rollback journal header exceeds recovery bound"
            );
        }
    }
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! Existing-only settings observation. A diagnosis confers no setup authority.
use super::*;
use crate::store_fs::{OwnershipFile, acquire_existing_file};
use airk_process::directory::OpenedDirectory;
use rusqlite::{ErrorCode, OpenFlags};
use std::io::ErrorKind;
use stopped_recovery::CapturedFile;

const OWNER: &str = "service-1.4.owner.json";
const GENESIS: &str = "index-catalog-genesis.json";
const JOURNAL: &str = "service-1.4.sqlite3-journal";

#[derive(Debug, PartialEq, Eq)]
pub enum SettingsDiagnosis {
    Healthy,
    Missing { has_leftover_state_files: bool },
    Damaged { detail: String },
    LockedOrUnreadable { detail: String },
    UnsupportedFormat { detail: String },
}

#[derive(Debug)]
struct Damage(&'static str);

impl std::fmt::Display for Damage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Damage {}

impl ServiceRegistry {
    /// Inspect an existing, canonical control directory that Setup verified as
    /// connected and private. This acquires existing locks without creating
    /// them, and never initializes or recovers a source database.
    pub fn diagnose_existing_settings(root: &Path) -> SettingsDiagnosis {
        match diagnose(root) {
            Ok(diagnosis) => diagnosis,
            Err(error) => classify(error),
        }
    }
}

fn diagnose(root: &Path) -> Result<SettingsDiagnosis> {
    let root = root.canonicalize()?;
    let directory = OpenedDirectory::open(&root)?;
    crate::private_storage::require_file_owner(directory.as_file())?;
    let _leases = existing_leases(&root)?;
    let result = inspect(&root);
    // In particular, absence cannot be claimed after the drive went away or
    // an empty directory was substituted for the recorded state.
    ensure!(
        directory.identity()? == OpenedDirectory::open(&root)?.identity()?,
        "the state folder changed during inspection"
    );
    result
}

fn existing_leases(root: &Path) -> Result<Vec<OwnershipFile>> {
    let mut leases = Vec::new();
    for name in [
        "instance-1.4.lock",
        "embedding-1.4.lock",
        "source-watch-1.4.lock",
    ] {
        match fs::symlink_metadata(root.join(name)) {
            Ok(_) => leases.push(acquire_existing_file(root, name)?),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    for (index, entry) in fs::read_dir(root)?.enumerate() {
        ensure!(index < 16384, "settings ownership census exceeds its limit");
        let name = entry?.file_name();
        if let Some(name) = name.to_str()
            && name.starts_with("worker-1.4-")
            && name.ends_with(".lock")
        {
            ensure!(leases.len() < 4099, "too many settings ownership locks");
            leases.push(acquire_existing_file(root, name)?);
        }
    }
    Ok(leases)
}

fn existing_file(root: &Path, name: &str) -> Result<Option<fs::Metadata>> {
    let path = root.join(name);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(metadata) => {
            ensure!(
                metadata.is_file(),
                "{} is not a regular file",
                path.display()
            );
            let metadata = live_wal::owned_metadata(&path, false)?;
            // The main database must only be opened through SQLite. An unrelated
            // POSIX descriptor could drop this process's SQLite record locks.
            #[cfg(unix)]
            if name != live_wal::DATABASE {
                use std::os::unix::fs::OpenOptionsExt;
                let file = fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                    .open(&path)?;
                crate::private_storage::require_file_owner(&file)?;
            }
            Ok(Some(metadata))
        }
    }
}

fn inspect(root: &Path) -> Result<SettingsDiagnosis> {
    let database = root.join(live_wal::DATABASE);
    let metadata = existing_file(root, live_wal::DATABASE)?;
    let log = existing_file(root, live_wal::LOG)?;
    let shared = existing_file(root, live_wal::SHARED)?;
    let journal = existing_file(root, JOURNAL)?;
    let owner = existing_file(root, OWNER)?;
    let genesis = existing_file(root, GENESIS)?;
    let Some(metadata) = metadata else {
        ensure!(
            log.is_none(),
            Damage("the settings database is missing but its write-ahead log remains")
        );
        return Ok(SettingsDiagnosis::Missing {
            has_leftover_state_files: shared.is_some()
                || journal.is_some()
                || owner.is_some()
                || genesis.is_some(),
        });
    };

    let connection = live_wal::open(
        &database,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
        live_wal::Mode::Delete,
    )?;
    live_wal::lock_for_diagnosis(&connection)?;
    let mut header = [0; live_wal::HEADER_BYTES];
    ensure!(
        metadata.len() >= header.len() as u64,
        Damage("the settings database header is incomplete")
    );
    live_wal::read_header(&connection, &mut header)?;
    ensure!(
        &header[..16] == b"SQLite format 3\0",
        Damage("the settings database header is damaged")
    );
    live_wal::require_format(&header)?;
    ensure!(
        metadata.len() <= MAX_DATABASE_BYTES,
        "settings database exceeds inspection bound"
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let _busy = scope::busy_scope(Some(deadline), None);
    match &header[18..20] {
        [1, 1] => {
            live_wal::inspect(root, live_wal::Mode::Delete, false, false)?;
            validate(root, connection, owner.is_some(), deadline)?;
        }
        [2, 2] => {
            #[cfg(windows)]
            live_wal::require_local_volume(&crate::managed_collection::open_owned_unaliased(
                &database, false,
            )?)?;
            #[cfg(unix)]
            live_wal::require_local_volume(&database)?;
            // SQLite may update read marks when opening a WAL even with a read-only
            // connection. Only the private copy may acquire shared memory.
            ensure!(journal.is_none(), RegistryWalRefusal::RecoveryRequired);
            if log.is_none() && shared.is_some() {
                // The native WAL reader refuses a missing log with its old
                // shared index still present. A clean close can remove both.
                ensure!(
                    existing_file(root, live_wal::LOG)?.is_none(),
                    "the settings write-ahead log changed during inspection"
                );
                return Err(Damage("the settings write-ahead log is missing").into());
            }
            let mut log = log
                .map(|_| CapturedFile::open(root.join(live_wal::LOG), live_wal::MAX_LOG_BYTES))
                .transpose()?;
            if let Some(log) = &mut log
                && let Err(error) = catalog::wal::validate_stopped_log(&log.bytes)
            {
                log.unchanged()?;
                if error.is::<catalog::wal::WalDamage>() {
                    return Err(error.context(Damage("the settings write-ahead log is damaged")));
                }
                return Err(error);
            }
            let mut main = vec![0; usize::try_from(metadata.len())?];
            live_wal::read_main(&connection, &mut main)?;
            let scratch = tempfile::Builder::new()
                .prefix("airk-settings-check-")
                .tempdir()?;
            // macOS may expose its temporary directory through /var. SQLite
            // rejects aliases anywhere in the path when opened with NOFOLLOW.
            let scratch_path = scratch.path().canonicalize()?;
            let preview = scratch_path.join(live_wal::DATABASE);
            fs::write(&preview, &main)?;
            if let Some(log) = &log {
                fs::write(scratch_path.join(live_wal::LOG), &log.bytes)?;
            }
            let preview = live_wal::open(
                &preview,
                OpenFlags::SQLITE_OPEN_READ_WRITE,
                live_wal::Mode::Wal,
            )?;
            let result = validate(root, preview, owner.is_some(), deadline);
            if let Some(log) = &mut log {
                log.unchanged()?;
            } else {
                ensure!(
                    existing_file(root, live_wal::LOG)?.is_none(),
                    "the settings write-ahead log changed during inspection"
                );
            }
            let mut current = vec![0; main.len()];
            live_wal::read_main(&connection, &mut current)?;
            ensure!(
                main == current,
                "settings database changed during inspection"
            );
            result?;
        }
        _ => {
            return Ok(SettingsDiagnosis::UnsupportedFormat {
                detail: "the database uses an unsupported journal format".into(),
            });
        }
    }
    Ok(SettingsDiagnosis::Healthy)
}

fn validate(
    root: &Path,
    connection: Connection,
    has_owner: bool,
    deadline: std::time::Instant,
) -> Result<()> {
    connection.progress_handler(1024, Some(move || std::time::Instant::now() >= deadline))?;
    connection.execute_batch("PRAGMA query_only=ON; BEGIN;")?;
    catalog::require_schema(&connection)?;
    let check: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    ensure!(
        check == "ok",
        Damage("SQLite reported damaged settings pages")
    );
    for table in ["service_meta", "index_catalog_meta", "projects"] {
        let present: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
            [table],
            |row| row.get(0),
        )?;
        ensure!(present, Damage("a required AIRK settings table is missing"));
    }
    // Check newer catalog contracts before interpreting a missing or damaged
    // ownership record as proof of damage.
    if catalog::admitted(&connection)? {
        catalog::state(&connection)?;
    }
    ensure!(
        has_owner,
        Damage("the settings ownership record is missing")
    );
    let receipt = owner(root, true, Incarnation::from_bytes([0; 16]))?;
    ensure!(
        receipt.ready,
        Damage("the settings ownership record is incomplete")
    );
    let registry = ServiceRegistry::validate_existing_connection(
        root.to_path_buf(),
        connection,
        receipt.incarnation,
        None,
        Some(deadline),
    )?;
    ensure!(
        registry
            .catalog_state()?
            .is_some_and(|state| state.activated),
        "settings catalog admission is incomplete"
    );
    Ok(())
}

fn classify(error: anyhow::Error) -> SettingsDiagnosis {
    let detail = format!("{error:#}");
    if error.is::<catalog::RegistrySchemaUnsupported>()
        || error.is::<runtime_contract::RuntimeContractUnsupported>()
        || matches!(
            error.downcast_ref::<RegistryWalRefusal>(),
            Some(RegistryWalRefusal::LocalVolumeRequired)
        )
        || error.chain().any(|cause| {
            matches!(
                cause.to_string().as_str(),
                "unsupported service registry format"
                    | "unsupported registry table, index, foreign-key or trigger shape"
                    | "catalog schema identity is unsupported"
            )
        })
    {
        SettingsDiagnosis::UnsupportedFormat { detail }
    } else if error.is::<Damage>()
        || matches!(
            error
                .downcast_ref::<rusqlite::Error>()
                .and_then(rusqlite::Error::sqlite_error_code),
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
        )
        || error
            .downcast_ref::<serde_json::Error>()
            .is_some_and(|error| error.is_syntax() || error.is_eof())
    {
        SettingsDiagnosis::Damaged { detail }
    } else {
        SettingsDiagnosis::LockedOrUnreadable { detail }
    }
}

#[cfg(test)]
mod tests;

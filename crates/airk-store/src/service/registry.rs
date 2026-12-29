// SPDX-License-Identifier: Apache-2.0
//! Bounded service-only registry. It never opens collection indexes or source files.
use super::ProjectLease;
use airk_core::{
    identity::{Incarnation, Sha256Digest, framed_digest},
    service::{
        MAX_PROJECT_REGISTRATION_BYTES, ProjectBinding, ProjectPage, ProjectRegistration,
        RegisteredProject,
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const APPLICATION: i64 = 0x41535256;
const MAX_DATABASE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_PROJECTS: usize = 1024;

pub mod catalog;

pub mod checkpoint;

pub mod runtime_contract;

mod source_relationships;
pub use source_relationships::source_relation;

mod live_wal;
pub use live_wal::RegistryWalRefusal;
mod scope;
mod write_diagnostics;
use write_diagnostics::RegistryWrite;
pub use write_diagnostics::{RegistryWriteTiming, with_registry_write_log};
mod selection_recovery;
mod settings_diagnosis;
pub use settings_diagnosis::SettingsDiagnosis;
mod stopped_recovery;
pub use scope::{
    SavedReadCancel, SavedScopeExpired, SavedScopeObservation, SavedScopeResolution,
    SavedScopeStamp, source_scope_retryable,
};
pub use selection_recovery::RebuildStorageMissing;

/// Verify the physical file set after stopped recovery. The caller owns the
/// stopped directory. The shared index is derived, so only its name, owner,
/// link count and size are evidence. The authoritative WAL must be empty.
pub fn validate_stopped_registry_files(database: &Path) -> Result<()> {
    let root = database
        .parent()
        .context("stopped registry parent missing")?;
    ensure!(
        database
            .file_name()
            .is_some_and(|name| name == live_wal::DATABASE),
        "unexpected stopped registry filename"
    );
    let mode = live_wal::mode(database)?;
    live_wal::inspect(root, mode, false, false)?;
    let wal = root.join(live_wal::LOG);
    match mode {
        live_wal::Mode::Delete => ensure!(
            !wal.try_exists()? && !root.join(live_wal::SHARED).try_exists()?,
            "stopped DELETE registry has unexpected WAL files"
        ),
        live_wal::Mode::Wal => ensure!(
            live_wal::owned_metadata(&wal, false)?.len() == 0,
            "stopped registry WAL has not been checkpointed"
        ),
    }
    ensure!(
        !root.join("service-1.4.sqlite3-journal").try_exists()?,
        "stopped registry has an unsettled rollback journal"
    );
    Ok(())
}

/// Identifies SQLite lock contention. It does not establish whether an
/// enclosing operation has already performed any effects.
pub fn is_sqlite_contention(error: &anyhow::Error) -> bool {
    matches!(
        error
            .downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// Only callers that have established a read-only operation may retry this failure.
/// Corruption, I/O, validation and missing records remain ordinary failures.
///
/// The rules of a group can need the publication of a folder, so the folder's
/// own lock counts as well as the registry's.
pub fn is_read_contention(error: &anyhow::Error) -> bool {
    error.is::<super::collection::SelectionContention>() || is_sqlite_contention(error)
}

mod integrity_guard;
mod jobs;
pub use jobs::{CommittedScan, ExclusionJobNotCancelable};
pub(crate) mod owner_session;
pub use integrity_guard::{AuditDrainProof, AuditEvidence, IntegrityAuditState};
mod progress;
mod source_isolation;
pub use source_isolation::SourceBoundary;
mod watch;
pub use watch::WatchProject;
mod events;
mod freshness;
mod inspection;
mod maintenance;

mod background;
pub use background::audit::{
    APPLY_SUSPEND_MS, AutomaticAuditContext, AutomaticAuditPreempt, REVIEW_AUDIT_SUSPEND_MS,
    YieldAuditObservation,
};
mod recovery;
pub use recovery::{
    HelperRecoveryClear, HelperRecoverySnapshot, RecoveryBudget, RecoveryCondition, WaitingRecovery,
};
mod cleanup;
mod configuration;
mod lifecycle;
pub use lifecycle::ExistingLifecycleLedger;
mod project_removal;
mod unregistration;

pub struct ServiceRegistry {
    root: PathBuf,
    connection: Connection,
    /// Answers about registered directories, while a call may not ask for them.
    look: Option<catalog::look::Look>,
    /// What the exclusion that is accepted next names, read just before.
    new_folders: Vec<(
        airk_core::index_catalog::DenyId,
        catalog::remembered::AtPath,
    )>,
}

#[derive(Clone, Copy)]
enum ExistingWrite {
    Maintenance(Incarnation),
    Lifecycle(Incarnation),
    StoppedRecovery(Incarnation),
}
impl ExistingWrite {
    fn namespace(self) -> Incarnation {
        match self {
            Self::Maintenance(namespace)
            | Self::Lifecycle(namespace)
            | Self::StoppedRecovery(namespace) => namespace,
        }
    }
}

impl ServiceRegistry {
    /// Canonical root of this already opened native registry. Metadata only;
    /// this path is not an authorization credential or a model provisioning request.
    pub fn control_root(&self) -> &Path {
        &self.root
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Owner {
    format: u32,
    root: String,
    incarnation: Incarnation,
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    digest: Option<Sha256Digest>,
    /// Admission fence bound to the owned genesis intent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalog_upgrade: Option<Incarnation>,
}

impl Owner {
    fn checksum(&self) -> Sha256Digest {
        framed_digest(
            b"airk/service-registry-owner/2",
            &[
                self.root.as_bytes(),
                self.incarnation.as_bytes(),
                &[u8::from(self.ready)],
            ],
        )
    }

    fn complete(mut self, root: &Path) -> Result<()> {
        self.ready = true;
        self.digest = Some(self.checksum());
        let mut temporary = tempfile::NamedTempFile::new_in(root)?;
        temporary.write_all(&serde_json::to_vec(&self)?)?;
        temporary.as_file().sync_all()?;
        temporary.persist(root.join("service-1.4.owner.json"))?;
        crate::store_fs::sync_parent(root)
    }
}

fn owner(root: &Path, existed: bool, incarnation: Incarnation) -> Result<Owner> {
    let receipt = owner_record(root, existed, incarnation)?;
    ensure!(receipt.catalog_upgrade.is_none(), catalog::AdmissionPending);
    Ok(receipt)
}

fn owner_record(root: &Path, existed: bool, incarnation: Incarnation) -> Result<Owner> {
    let path = root.join("service-1.4.owner.json");
    let root_text = root
        .to_str()
        .context("service runtime root must be UTF-8")?;
    ensure!(
        root_text.len() <= 4096,
        "service runtime root exceeds budget"
    );
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            ensure!(
                metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() <= 16384,
                "invalid service registry owner"
            );
            crate::managed_collection::reject_file_aliases(&path, &metadata)?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    metadata.file_attributes() & 0x400 == 0,
                    "redirected service registry owner"
                );
            }
            let mut bytes = Vec::new();
            fs::File::open(path)?.take(16385).read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= 16384,
                "service registry owner exceeds budget"
            );
            let owner: Owner = serde_json::from_slice(&bytes)?;
            ensure!(
                owner.root == root_text
                    && owner.format == 2
                    && owner.digest == Some(owner.checksum()),
                "foreign service registry owner"
            );
            Ok(owner)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            ensure!(!existed, "service registry has no ownership receipt");
            let mut owner = Owner {
                format: 2,
                root: root_text.into(),
                incarnation,
                ready: false,
                digest: None,
                catalog_upgrade: None,
            };
            owner.digest = Some(owner.checksum());
            let mut temporary = tempfile::NamedTempFile::new_in(root)?;
            temporary.write_all(&serde_json::to_vec(&owner)?)?;
            temporary.as_file().sync_all()?;
            temporary.persist_noclobber(path)?;
            crate::store_fs::sync_parent(root)?;
            Ok(owner)
        }
        Err(error) => Err(error.into()),
    }
}

/// Read an already completed namespace without creating or opening a database.
/// Installed-state receipts use this before any directory/registry recovery.
pub fn retained_namespace(root: &Path) -> Result<Incarnation> {
    let root = root.canonicalize()?;
    let path = root.join("service-1.4.sqlite3");
    let metadata =
        fs::symlink_metadata(&path).context("initialized service registry is missing")?;
    ensure!(
        metadata.is_file()
            && !metadata.file_type().is_symlink()
            && metadata.len() > 0
            && metadata.len() <= MAX_DATABASE_BYTES,
        "initialized service registry is unavailable or redirected"
    );
    crate::managed_collection::reject_file_aliases(&path, &metadata)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "redirected service registry"
        );
    }
    // Another format is refused from the file header alone, before its owner
    // receipt is read or SQLite recovers anything.
    live_wal::mode(&path)?;
    let receipt = owner(&root, true, Incarnation::from_bytes([0; 16]))?;
    ensure!(
        receipt.ready,
        "service registry initialization is incomplete"
    );
    Ok(receipt.incarnation)
}

// Shared registration transaction: direct registration and reviewed catalog
// reservation retain the same collision, removal, isolation and setup rules.
enum RegistrationAdmission<'a> {
    Legacy,
    Reserved(&'a catalog::setup::IndexSetupReceipt),
}

fn register_project_in(
    connection: &Connection,
    runtime: &Path,
    registration: &ProjectRegistration,
    setup_watch: Option<bool>,
    only_if_missing: bool,
    admission: RegistrationAdmission<'_>,
) -> Result<()> {
    let payload = serde_json::to_vec(registration)?;
    catalog::setup::require_registration_admission(connection, registration, admission)?;
    source_isolation::validate(connection, runtime, registration, &[])?;
    let removed: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM service_removed_projects WHERE binding=?1 OR root_identity=?2)",
        params![registration.binding.to_string(), project_removal::removed_root_identity(&registration.root).to_string()],
        |row| row.get(0),
    )?;
    ensure!(
        !only_if_missing || !removed,
        "project_was_removed_refresh_registration"
    );
    if !only_if_missing {
        connection.execute(
            "DELETE FROM service_removed_projects WHERE binding=?1 OR root_identity=?2",
            params![
                registration.binding.to_string(),
                project_removal::removed_root_identity(&registration.root).to_string()
            ],
        )?;
    }
    if only_if_missing {
        let concurrent_owner:bool=connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE binding<>?1 AND json_extract(payload,'$.root')=?2)",
            params![registration.binding.to_string(),registration.root],|row|row.get(0))?;
        ensure!(
            !concurrent_owner,
            "source_registration_changed_refresh_registration"
        );
    }
    let existing: Option<Vec<u8>> = connection
        .query_row(
            "SELECT substr(payload,1,20481) FROM projects WHERE binding=?1",
            [registration.binding.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let mut newly_active = existing.is_none();
    if let Some(existing) = existing {
        ensure!(
            existing == payload,
            "service registration binding collision"
        );
        if only_if_missing {
            let registered: bool = connection.query_row(
                "SELECT registered FROM projects WHERE binding=?1",
                [registration.binding.to_string()],
                |row| row.get(0),
            )?;
            ensure!(registered, "project_was_removed_refresh_registration");
        }
        let cleanup: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM service_jobs j JOIN service_configuration c ON c.job=j.id WHERE j.project=?1 AND j.state IN('pending','running') AND json_extract(CAST(c.payload AS TEXT),'$.request.configuration.operation') IN('prepare_derived_cleanup','delete_derived'))",
            [registration.binding.to_string()], |row| row.get(0))?;
        ensure!(
            !cleanup,
            "derived cleanup is still pending; inspect its native receipt before registering"
        );
        let barrier: bool = connection.query_row(
            "SELECT cleanup_guard IS NOT NULL FROM projects WHERE binding=?1",
            [registration.binding.to_string()],
            |row| row.get(0),
        )?;
        ensure!(
            !barrier,
            "finish the captured derived cleanup before registering this project"
        );
        if connection.execute(
            "UPDATE projects SET registered=1,paused=0 WHERE binding=?1 AND registered=0",
            [registration.binding.to_string()],
        )? == 1
        {
            newly_active = true;
            background::audit::automatic::resume(connection, registration.binding)?;
            bump(connection)?;
        }
    } else {
        let collision: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE json_extract(payload,'$.data_root')=?1 AND json_extract(payload,'$.collection')=?2)",
            params![registration.data_root,registration.collection], |row| row.get(0),
        )?;
        ensure!(
            !collision,
            "collection storage is already registered to another source root"
        );
        let count: i64 =
            connection.query_row("SELECT count(*) FROM projects", [], |row| row.get(0))?;
        ensure!(
            count >= 0 && count < MAX_PROJECTS as i64,
            "service project registration capacity exhausted"
        );
        connection.execute(
            "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,(SELECT request_epoch FROM service_meta WHERE id=1),0,1)",
            params![registration.binding.to_string(), payload],
        )?;
        bump(connection)?;
    }
    if removed && !newly_active {
        bump(connection)?;
    }
    if newly_active && let Some(enabled) = setup_watch {
        schedule_project_setup(connection, registration.binding, enabled)?;
    }
    Ok(())
}

fn schedule_project_setup(
    connection: &Connection,
    binding: ProjectBinding,
    enabled: bool,
) -> Result<()> {
    watch::ensure_row(connection, binding)?;
    connection.execute("UPDATE service_watch SET enabled=?1,configuration_epoch=configuration_epoch+1,requested=requested+CASE WHEN ?1 THEN 1 ELSE 0 END,attempts=0,next_ms=0,blocked_revision=NULL,backend=CASE WHEN ?1 THEN 'periodic_fallback' ELSE 'disabled' END,native_roots=0 WHERE project=?2",params![enabled,binding.to_string()])?;
    background::set(connection, binding, true)?;
    Ok(())
}

fn bump(connection: &Connection) -> Result<()> {
    let revision: i64 =
        connection.query_row("SELECT revision FROM service_meta WHERE id=1", [], |row| {
            row.get(0)
        })?;
    let next = revision
        .checked_add(1)
        .context("service registry revision exhausted")?;
    connection.execute("UPDATE service_meta SET revision=?1 WHERE id=1", [next])?;
    Ok(())
}

fn project_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(Vec<u8>, i64, bool)> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
}

fn decode(bytes: &[u8], epoch: i64, paused: bool) -> Result<RegisteredProject> {
    ensure!(
        bytes.len() <= MAX_PROJECT_REGISTRATION_BYTES && epoch >= 0,
        "invalid service registration record"
    );
    let registration: ProjectRegistration = serde_json::from_slice(bytes)?;
    registration.validate()?;
    Ok(RegisteredProject {
        registration,
        fencing_generation: epoch as u64,
        paused,
    })
}

/// A bounded component read owns a deferred transaction when called alone
/// and borrows the caller's snapshot when composing a complete observation.
enum RegistryRead<'a> {
    Owned(rusqlite::Transaction<'a>),
    Snapshot(&'a Connection),
}

impl std::ops::Deref for RegistryRead<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        match self {
            Self::Owned(transaction) => transaction,
            Self::Snapshot(connection) => connection,
        }
    }
}

impl RegistryRead<'_> {
    fn commit(self) -> rusqlite::Result<()> {
        match self {
            Self::Owned(transaction) => transaction.commit(),
            Self::Snapshot(_) => Ok(()),
        }
    }
}

struct RegistryReadSnapshot<'a> {
    registry: &'a mut ServiceRegistry,
}

impl Drop for RegistryReadSnapshot<'_> {
    fn drop(&mut self) {
        if !self.registry.connection.is_autocommit() {
            let _ = self.registry.connection.execute_batch("ROLLBACK");
        }
    }
}

impl ServiceRegistry {
    fn read_transaction(&self) -> rusqlite::Result<RegistryRead<'_>> {
        if self.connection.is_autocommit() {
            self.connection
                .unchecked_transaction()
                .map(RegistryRead::Owned)
        } else {
            Ok(RegistryRead::Snapshot(&self.connection))
        }
    }

    /// Observe only an existing completed registry. Never initialize, migrate,
    /// prune receipts, or acquire service ownership for down-service diagnostics.
    pub fn open_saved(root: &Path) -> Result<Self> {
        Self::open_saved_before(root, None)
    }
    pub fn open_saved_before(root: &Path, deadline: Option<std::time::Instant>) -> Result<Self> {
        Self::open_existing(root, deadline, None)
    }

    /// Observe a saved registry under one deadline and cancellation scope on this thread.
    /// The callback runs synchronously and the read-only connection closes before the scope ends.
    pub fn with_saved_before<T>(
        root: &Path,
        deadline: Option<std::time::Instant>,
        cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
        read: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let _busy = scope::busy_scope(deadline, cancel);
        let mut registry = Self::open_saved_before(root, deadline)?;
        let result = read(&mut registry)?;
        scope::scope_remaining(deadline)?;
        Ok(result)
    }

    /// Limit lock waits across a native turn, including nested saved opens.
    /// The caller decides whether its completed outcome may outlive the budget.
    pub fn with_busy_deadline<T>(
        &mut self,
        deadline: std::time::Instant,
        turn: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let _busy = scope::busy_scope(Some(deadline), None);
        scope::scope_remaining(Some(deadline))?;
        turn(self)
    }

    /// Open a new query-only connection and pin one committed snapshot for
    /// all parts of a read. A later writer commit cannot invalidate this view.
    pub fn with_saved_snapshot_before<T>(
        root: &Path,
        deadline: std::time::Instant,
        read: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        Self::with_saved_before(root, Some(deadline), None, |registry| {
            registry.with_read_snapshot(read)
        })
    }

    /// Compose one observation against the connection's current committed
    /// view. The first read pins it, and component readers share that view.
    /// The caller supplies the lock deadline and only invokes read handlers.
    pub fn with_read_snapshot<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        ensure!(
            self.connection.is_autocommit(),
            "cannot begin a registry read snapshot inside a transaction"
        );
        self.connection.execute_batch("BEGIN DEFERRED")?;
        let snapshot = RegistryReadSnapshot { registry: self };
        let value = read(snapshot.registry)?;
        snapshot.registry.connection.execute_batch("ROLLBACK")?;
        Ok(value)
    }

    /// The namespace of a saved registry, authenticated by one read-only open that waits for a
    /// writer until `deadline` and stops waiting as soon as `cancel` is set. The connection is
    /// closed; the namespace is not queried again.
    pub fn saved_namespace_before(
        root: &Path,
        deadline: Option<std::time::Instant>,
        cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<Incarnation> {
        let _busy = scope::busy_scope(deadline, cancel);
        let (_, namespace) = Self::open_existing_with_namespace(root, deadline, None)?;
        Ok(namespace)
    }

    /// Mutate only an existing activated registry while the actual native owner
    /// exclusion remains borrowed. Never create, migrate, or rewrite its owner.
    pub fn with_existing_maintenance<T>(
        lease: &super::ServiceLease,
        expected_namespace: Incarnation,
        action: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let mut registry = Self::open_existing(
            lease.root(),
            None,
            Some(ExistingWrite::Maintenance(expected_namespace)),
        )?;
        action(&mut registry)
    }

    fn open_existing(
        root: &Path,
        deadline: Option<std::time::Instant>,
        writable: Option<ExistingWrite>,
    ) -> Result<Self> {
        Ok(Self::open_existing_with_namespace(root, deadline, writable)?.0)
    }

    /// [`Self::open_existing`] and the namespace that open authenticated against the database.
    fn open_existing_with_namespace(
        root: &Path,
        deadline: Option<std::time::Instant>,
        writable: Option<ExistingWrite>,
    ) -> Result<(Self, Incarnation)> {
        scope::scope_remaining(deadline)?;
        let root = root.canonicalize()?;
        let namespace = retained_namespace(&root)?;
        if let Some(expected) = writable.map(ExistingWrite::namespace) {
            ensure!(
                namespace == expected,
                "maintenance registry namespace changed"
            );
        }
        let path = root.join(live_wal::DATABASE);
        let mode = live_wal::mode(&path)?;
        live_wal::inspect(&root, mode, writable.is_some(), false)?;
        #[cfg(test)]
        scope::record_saved_open();
        let flags = if writable.is_some() {
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        let _busy = scope::busy_scope(deadline, None);
        scope::scope_remaining(deadline)?;
        let connection = live_wal::open(&path, flags, mode)?;
        connection.busy_handler(Some(scope::busy))?;
        if mode == live_wal::Mode::Wal && writable.is_some() {
            live_wal::configure_writer(&connection, &root)?;
        }
        let registry =
            Self::validate_existing_connection(root, connection, namespace, writable, deadline)?;
        #[cfg(test)]
        scope::deadline_tests::after_open();
        Ok((registry, namespace))
    }

    fn validate_existing_connection(
        root: PathBuf,
        connection: Connection,
        namespace: Incarnation,
        writable: Option<ExistingWrite>,
        deadline: Option<std::time::Instant>,
    ) -> Result<Self> {
        // One busy decision for every statement of the open, from the absolute deadline.
        let _busy = scope::busy_scope(deadline, None);
        scope::scope_remaining(deadline)?;
        connection.busy_handler(Some(scope::busy))?;
        if writable.is_none() {
            connection.execute_batch("PRAGMA query_only=ON;")?;
        }
        connection.execute_batch("PRAGMA cache_size=-8192;")?;
        scope::scope_remaining(deadline)?;
        catalog::require_schema(&connection)?;
        scope::scope_remaining(deadline)?;
        catalog::validate_format(&connection)?;
        if writable.is_some() {
            lifecycle::require_policy(&connection)?;
        }
        let admitted = catalog::admitted(&connection)?;
        ensure!(
            admitted || !matches!(writable, Some(ExistingWrite::Maintenance(_))),
            "unsupported_existing_registry_write: maintenance requires an activated catalog"
        );
        if admitted {
            ensure!(
                catalog::state(&connection)?.activated,
                catalog::AdmissionPending
            );
        }
        connection.execute_batch("PRAGMA foreign_keys=ON;")?;
        let registry = Self {
            root,
            connection,
            look: None,
            new_folders: Vec::new(),
        };
        scope::scope_remaining(deadline)?;
        ensure!(
            registry.incarnation()? == namespace,
            "service registry ownership mismatch"
        );
        scope::scope_remaining(deadline)?;
        Ok(registry)
    }

    /// Read-only planning fence before a native adapter creates derived storage.
    /// The authoritative reservation repeats the same checks in its transaction.
    pub fn preflight_source_isolation(
        &self,
        proposed: &ProjectRegistration,
        additional: &[String],
    ) -> Result<()> {
        source_isolation::preflight(&self.connection, &self.root, proposed, additional)
    }

    /// Native adapter establishes owner-only directory permissions before opening this ledger.
    /// Incarnation is allocated by the kernel; existing ledgers preserve their saved identity.
    pub fn open(root: &Path, incarnation: Incarnation) -> Result<Self> {
        Self::open_inner(root, incarnation, false)
    }

    /// The process owner converts the authenticated registry before workers start.
    pub fn open_for_service(lease: &super::ServiceLease, incarnation: Incarnation) -> Result<Self> {
        Self::open_inner(lease.root(), incarnation, true)
    }

    /// Release accumulated WAL storage off the request path.
    pub fn checkpoint_wal_pressure(&self) -> Result<()> {
        if live_wal::mode(&self.root.join(live_wal::DATABASE))? == live_wal::Mode::Wal {
            live_wal::relieve_pressure(&self.connection, &self.root)?;
        }
        Ok(())
    }

    fn open_inner(root: &Path, incarnation: Incarnation, startup: bool) -> Result<Self> {
        let root = root.canonicalize()?;
        let _initialization =
            super::acquire_file_for(&root, "service-1.4.initialize.lock", Duration::from_secs(2))?;
        let path = root.join("service-1.4.sqlite3");
        let existed = path.try_exists()?;
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            ensure!(
                metadata.is_file()
                    && !metadata.file_type().is_symlink()
                    && metadata.len() <= MAX_DATABASE_BYTES,
                "invalid service registry file"
            );
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    metadata.file_attributes() & 0x400 == 0,
                    "redirected service registry"
                );
            }
        }
        let mode = if existed {
            live_wal::mode(&path)?
        } else {
            live_wal::Mode::Delete
        };
        live_wal::inspect(&root, mode, true, startup && existed)?;
        let owner = owner(&root, existed, incarnation)?;
        ensure!(
            !owner.ready || existed,
            "initialized service registry is missing"
        );
        let mut flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE;
        if !existed {
            flags |= rusqlite::OpenFlags::SQLITE_OPEN_CREATE;
        }
        let mut connection = live_wal::open(&path, flags, mode)?;
        connection.busy_handler(Some(scope::busy))?;
        if mode == live_wal::Mode::Wal {
            live_wal::configure_writer(&connection, &root)?;
        }
        let mut initialize = !existed;
        if existed {
            let blank = connection
                .pragma_query_value(None, "application_id", |row| Ok(row.get::<_, i64>(0)? == 0))?
                && connection.pragma_query_value(None, "user_version", |row| {
                    Ok(row.get::<_, i64>(0)? == 0)
                })?;
            if blank {
                ensure!(!owner.ready, "initialized service registry is empty");
                let tables: i64 = connection.query_row(
                    "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
                    [],
                    |row| row.get(0),
                )?;
                ensure!(tables == 0, "unsupported uninitialized service registry");
                initialize = true;
            } else {
                catalog::validate_format(&connection)?;
                lifecycle::require_policy(&connection)?;
                if catalog::admitted(&connection)? {
                    ensure!(
                        catalog::state(&connection)?.activated,
                        catalog::AdmissionPending
                    );
                }
            }
        }
        connection
            .execute_batch(
                "PRAGMA page_size=4096; PRAGMA synchronous=FULL;
            PRAGMA max_page_count=8192; PRAGMA cache_size=-8192; PRAGMA foreign_keys=ON;",
            )
            .context("configure service registry SQLite connection")?;
        let page_size: i64 = connection.pragma_query_value(None, "page_size", |row| row.get(0))?;
        ensure!(page_size == 4096, "unsupported service registry page size");
        if initialize {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            catalog::create_schema(&transaction)?;
            transaction.execute(
                "INSERT INTO service_meta VALUES(1,?1,0,0)",
                [owner.incarnation.to_string()],
            )?;
            transaction.pragma_update(None, "application_id", APPLICATION)?;
            transaction.pragma_update(
                None,
                "user_version",
                airk_core::index_catalog::REGISTRY_SCHEMA,
            )?;
            transaction.commit()?;
        }
        let registry = Self {
            root,
            connection,
            look: None,
            new_folders: Vec::new(),
        };
        ensure!(
            registry.incarnation()? == owner.incarnation,
            "service registry identity disagrees with owner"
        );
        if !owner.ready {
            owner.complete(&registry.root)?;
        }
        if startup {
            live_wal::start(&registry.connection, &registry.root, mode).map_err(|error| {
                if error.is::<RegistryWalRefusal>() {
                    error
                } else {
                    error.context(RegistryWalRefusal::TransitionFailed)
                }
            })?;
        }
        Ok(registry)
    }

    pub fn incarnation(&self) -> Result<Incarnation> {
        let text: String = self.connection.query_row(
            "SELECT incarnation FROM service_meta WHERE id=1",
            [],
            |row| row.get(0),
        )?;
        text.parse()
    }

    pub fn register(&mut self, registration: &ProjectRegistration) -> Result<()> {
        self.register_with_setup(registration, None)
    }
    /// Registration and first setup are one durable intent, even if the client closes.
    pub fn register_with_setup(
        &mut self,
        registration: &ProjectRegistration,
        setup_watch: Option<bool>,
    ) -> Result<()> {
        self.register_project(registration, setup_watch, false)
    }
    /// Automatic recovery may create lost state, but cannot reactivate a tombstone.
    pub fn register_missing_with_setup(
        &mut self,
        registration: &ProjectRegistration,
        setup_watch: Option<bool>,
    ) -> Result<()> {
        self.register_project(registration, setup_watch, true)
    }
    fn register_project(
        &mut self,
        registration: &ProjectRegistration,
        setup_watch: Option<bool>,
        only_if_missing: bool,
    ) -> Result<()> {
        registration.validate()?;
        super::data_scope::check(
            Path::new(&registration.data_root),
            &self.root,
            self.incarnation()?,
        )?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        register_project_in(
            &transaction,
            &self.root,
            registration,
            setup_watch,
            only_if_missing,
            RegistrationAdmission::Legacy,
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn get(&self, binding: ProjectBinding) -> Result<RegisteredProject> {
        let (bytes, epoch, paused) = self
            .connection
            .query_row(
                "SELECT substr(payload,1,20481),epoch,paused FROM projects WHERE binding=?1 AND registered=1",
                [binding.to_string()],
                project_row,
            )
            .context("service project is not registered")?;
        let project = decode(&bytes, epoch, paused)?;
        ensure!(
            project.registration.binding == binding,
            "foreign service registration"
        );
        Ok(project)
    }

    pub fn is_registered(&self, binding: ProjectBinding) -> Result<bool> {
        self.connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE binding=?1 AND registered=1)",
                [binding.to_string()],
                |row| row.get(0),
            )
            .map_err(Into::into)
    }

    /// Administrative retained binding, including unregistered storage owners.
    pub fn retained_project(&self, binding: ProjectBinding) -> Result<RegisteredProject> {
        let (bytes, epoch, paused) = self.connection.query_row(
            "SELECT substr(payload,1,20481),epoch,paused FROM projects WHERE binding=?1",
            [binding.to_string()],
            project_row,
        )?;
        let project = decode(&bytes, epoch, paused)?;
        ensure!(
            project.registration.binding == binding,
            "foreign retained project binding"
        );
        Ok(project)
    }

    pub fn validate_inactive_worker(&self, lease: &ProjectLease) -> Result<ProjectRegistration> {
        ensure!(
            lease.derived,
            "inactive collection access requires the private cleanup owner"
        );
        jobs::worker_epoch(&self.connection, &self.root, lease)?;
        ensure!(
            !self.is_registered(lease.binding)?,
            "derived cleanup requires an unregistered project"
        );
        let registration = self.retained_project(lease.binding)?.registration;
        super::data_scope::check(
            Path::new(&registration.data_root),
            &self.root,
            self.incarnation()?,
        )?;
        Ok(registration)
    }

    /// Bounded identity-only ownership audit, including inactive registrations:
    /// a crash may have interrupted their actual worker drain.
    pub fn bindings(&self) -> Result<Vec<ProjectBinding>> {
        let mut statement = self
            .connection
            .prepare("SELECT binding FROM projects ORDER BY binding LIMIT 1025")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let bindings = rows.map(|row| row?.parse()).collect::<Result<Vec<_>>>()?;
        ensure!(
            bindings.len() <= MAX_PROJECTS,
            "service registration capacity exceeded"
        );
        Ok(bindings)
    }

    pub fn list(
        &mut self,
        after: Option<ProjectBinding>,
        expected_revision: Option<u64>,
        limit: usize,
    ) -> Result<ProjectPage> {
        self.list_role(after, expected_revision, limit, false)
    }
    pub fn list_inactive(
        &mut self,
        after: Option<ProjectBinding>,
        expected_revision: Option<u64>,
        limit: usize,
    ) -> Result<ProjectPage> {
        self.list_role(after, expected_revision, limit, true)
    }
    fn list_role(
        &mut self,
        after: Option<ProjectBinding>,
        expected_revision: Option<u64>,
        limit: usize,
        inactive: bool,
    ) -> Result<ProjectPage> {
        ensure!(
            (1..=32).contains(&limit) && (after.is_none() || expected_revision.is_some()),
            "invalid service registry page request"
        );
        let transaction = self.read_transaction()?;
        let revision: i64 =
            transaction.query_row("SELECT revision FROM service_meta WHERE id=1", [], |row| {
                row.get(0)
            })?;
        let revision = u64::try_from(revision).context("invalid service registry revision")?;
        ensure!(
            expected_revision.is_none_or(|expected| expected == revision),
            "service registry cursor expired"
        );
        let mut statement = transaction.prepare(
            "SELECT substr(payload,1,20481),epoch,paused FROM projects WHERE binding>?1 AND registered=?3 ORDER BY binding LIMIT ?2",
        )?;
        let mut rows = statement.query(params![
            after.map(|id| id.to_string()).unwrap_or_default(),
            (limit + 1) as i64,
            !inactive
        ])?;
        let mut projects = Vec::new();
        let mut bytes = 0usize;
        let mut more = false;
        while let Some(row) = rows.next()? {
            let (payload, epoch, paused) = project_row(row)?;
            let project = decode(&payload, epoch, paused)?;
            let encoded = serde_json::to_vec(&project)?.len();
            if projects.len() == limit || bytes.saturating_add(encoded) > 48 * 1024 {
                more = true;
                break;
            }
            bytes += encoded;
            projects.push(project);
        }
        let after = if more {
            Some(
                projects
                    .last()
                    .context("service registration cannot fit page budget")?
                    .registration
                    .binding,
            )
        } else {
            None
        };
        Ok(ProjectPage {
            revision,
            projects,
            after,
        })
    }

    pub fn pause(&mut self, binding: ProjectBinding, paused: bool) -> Result<()> {
        self.get(binding)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            transaction.execute(
                "UPDATE projects SET paused=?1 WHERE binding=?2 AND registered=1",
                params![paused, binding.to_string()]
            )? == 1,
            "service project is not registered"
        );
        if !paused {
            background::audit::automatic::resume(&transaction, binding)?;
        }
        bump(&transaction)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn admit_worker(&mut self, lease: &mut ProjectLease) -> Result<u64> {
        self.admit_worker_role(lease, false)
    }
    pub fn admit_derived_worker(&mut self, lease: &mut ProjectLease) -> Result<u64> {
        self.admit_worker_role(lease, true)
    }
    fn admit_worker_role(&mut self, lease: &mut ProjectLease, derived: bool) -> Result<u64> {
        ensure!(
            lease.root == self.root && lease.epoch.is_none(),
            "foreign or already admitted service worker lease"
        );
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let epoch: i64 = transaction.query_row(
            "SELECT epoch FROM projects WHERE binding=?1 AND registered=?2",
            params![lease.binding.to_string(), !derived],
            |row| row.get(0),
        )?;
        if derived {
            let pending: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM service_jobs j JOIN service_configuration c ON c.job=j.id WHERE j.project=?1 AND j.state IN('pending','running') AND json_extract(CAST(c.payload AS TEXT),'$.request.configuration.operation') IN('prepare_derived_cleanup','delete_derived'))",
                [lease.binding.to_string()], |row| row.get(0))?;
            ensure!(
                pending,
                "no accepted derived cleanup authorizes this worker"
            );
        }
        let next = epoch
            .checked_add(1)
            .context("service fencing generation exhausted")?;
        transaction.execute(
            "UPDATE projects SET epoch=?1 WHERE binding=?2",
            params![next, lease.binding.to_string()],
        )?;
        bump(&transaction)?;
        transaction.commit()?;
        lease.epoch = Some(next as u64);
        lease.derived = derived;
        Ok(next as u64)
    }
}

impl ServiceRegistry {
    /// Live service ownership only; this does not certify platform privacy or payload bytes.
    pub(crate) fn integrity_registration(
        &self,
        lease: &ProjectLease,
        bound: &super::data_scope::BoundDataRoot,
    ) -> Result<(ProjectRegistration, Incarnation, u64)> {
        ensure!(
            !lease.derived,
            "cleanup worker cannot publish integrity state"
        );
        let epoch = jobs::worker_epoch(&self.connection, &self.root, lease)?;
        ensure!(
            self.is_registered(lease.binding)?,
            "integrity worker registration removed"
        );
        let registration = self.get(lease.binding)?.registration;
        let namespace = self.incarnation()?;
        bound.require_identity(Path::new(&registration.data_root), &self.root, namespace)?;
        Ok((registration, namespace, epoch))
    }
}

#[cfg(test)]
mod stopped_recovery_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopening_current_registry_and_idle_plan_checks_do_not_take_a_write_reservation()
    -> Result<()> {
        let directory = tempfile::tempdir()?;
        let namespace = Incarnation::from_bytes([92; 16]);
        let mut owner = ServiceRegistry::open(directory.path(), namespace)?;
        let registration = project("reserved-reopen");
        owner.register(&registration)?;
        owner.configure_watch(registration.binding, true)?;
        let job = owner.enqueue_source_reconcile(
            registration.binding,
            namespace,
            Incarnation::from_bytes([93; 16]),
            1,
            1000,
        )?;
        owner.cancel_pending(job.id)?;
        let witness = Connection::open(directory.path().join("service-1.4.sqlite3"))?;
        let outcome = || {
            witness.query_row("SELECT job FROM service_source_outcomes", [], |row| {
                row.get::<_, String>(0)
            })
        };
        assert_eq!(outcome()?, job.id.to_string());
        let version =
            || witness.pragma_query_value(None, "data_version", |row| row.get::<_, i64>(0));
        let original = version()?;
        witness.execute_batch("BEGIN IMMEDIATE")?;
        let mut peer = ServiceRegistry::open(directory.path(), namespace)
            .context("reopen under an existing write reservation")?;
        assert_eq!(peer.incarnation()?, namespace);
        assert!(
            !peer
                .advance_maintenance_plans(1000)
                .context("observe idle plans under an existing write reservation")?
        );
        witness.execute_batch("ROLLBACK")?;
        assert_eq!(version()?, original);
        assert_eq!(outcome()?, job.id.to_string());
        Ok(())
    }

    #[test]
    fn saved_registry_snapshot_survives_an_overlapping_wal_commit_and_next_read_sees_it()
    -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().canonicalize()?;
        let namespace = Incarnation::from_bytes([91; 16]);
        drop(ServiceRegistry::open(&root, namespace).context("initialize isolated WAL register")?);
        let lease = super::super::ServiceLease::acquire(&root)?;
        let _owner = ServiceRegistry::open_for_service(&lease, namespace)?;
        let mut writer = ServiceRegistry::open(&root, namespace)?;
        let selection = project("saved-observation");
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let old_page = ServiceRegistry::with_saved_snapshot_before(&root, deadline, |reader| {
            let before = reader.list(None, None, 32)?;
            assert!(before.projects.is_empty());
            writer.register(&selection)?;
            writer.connection.execute_batch("BEGIN IMMEDIATE")?;
            assert!(!reader.is_registered(selection.binding)?);
            let after = reader.list(None, Some(before.revision), 32)?;
            assert!(after.projects.is_empty());
            Ok(after.revision)
        })?;
        let current = ServiceRegistry::with_saved_snapshot_before(&root, deadline, |reader| {
            assert!(reader.is_registered(selection.binding)?);
            reader.list(None, None, 32)
        })?;
        assert_ne!(current.revision, old_page);
        assert_eq!(current.projects.len(), 1);
        assert_eq!(current.projects[0].registration.binding, selection.binding);
        writer.connection.execute_batch("ROLLBACK")?;
        Ok(())
    }

    #[test]
    fn an_unwound_read_snapshot_releases_the_wal_owner_connection() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().canonicalize()?;
        let namespace = Incarnation::from_bytes([90; 16]);
        drop(ServiceRegistry::open(&root, namespace)?);
        let lease = super::super::ServiceLease::acquire(&root)?;
        let mut owner = ServiceRegistry::open_for_service(&lease, namespace)?;
        let project = project("snapshot-unwind");
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            owner.with_read_snapshot::<()>(|reader| {
                assert!(!reader.is_registered(project.binding)?);
                std::panic::panic_any("test panic inside the WAL snapshot");
            })
        }));
        assert_eq!(
            panic.unwrap_err().downcast_ref::<&str>(),
            Some(&"test panic inside the WAL snapshot")
        );
        assert!(owner.connection.is_autocommit());

        owner.connection.execute_batch("BEGIN IMMEDIATE")?;
        let nested = owner
            .with_read_snapshot::<()>(|_| panic!("nested snapshot callback must not run"))
            .unwrap_err();
        assert_eq!(
            nested.to_string(),
            "cannot begin a registry read snapshot inside a transaction"
        );
        assert!(!owner.connection.is_autocommit());
        owner.connection.execute_batch("ROLLBACK")?;

        owner.register(&project)?;
        assert!(ServiceRegistry::open_saved(&root)?.is_registered(project.binding)?);
        Ok(())
    }

    #[test]
    fn automatic_missing_registration_recovery_cannot_reactivate_a_removed_project() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut registry =
            ServiceRegistry::open(directory.path(), Incarnation::from_bytes([4; 16]))?;
        let p = project("startup-recovery");
        registry.register_missing_with_setup(&p, Some(true))?;
        assert!(registry.project_setup_pending(p.binding)?);
        registry.connection.execute(
            "UPDATE projects SET registered=0,paused=1 WHERE binding=?1",
            [p.binding.to_string()],
        )?;
        let before = registry.connection.total_changes();
        assert!(
            registry
                .register_missing_with_setup(&p, Some(true))
                .is_err()
        );
        assert_eq!(registry.connection.total_changes(), before);
        assert!(registry.get(p.binding).is_err());
        let replacement = ProjectRegistration::new(
            p.root.clone(),
            "/derived/new-location".into(),
            p.collection.clone(),
        )?;
        assert!(
            registry
                .register_missing_with_setup(&replacement, Some(true))
                .is_err(),
            "a new storage binding cannot bypass the source's removal"
        );
        assert_eq!(registry.connection.total_changes(), before);
        // An explicit Add project still has authority to reactivate it.
        registry.register_with_setup(&p, Some(true))?;
        assert!(registry.get(p.binding).is_ok());
        Ok(())
    }

    #[test]
    fn saved_registry_never_initializes_migrates_or_permits_mutation() -> Result<()> {
        let directory = tempfile::tempdir()?;
        assert!(ServiceRegistry::open_saved(directory.path()).is_err());
        assert!(fs::read_dir(directory.path())?.next().is_none());
        let namespace = Incarnation::from_bytes([7; 16]);
        let registration = project("saved");
        let mut writer = ServiceRegistry::open(directory.path(), namespace)?;
        writer.register(&registration)?;
        drop(writer);
        let path = directory.path().join("service-1.4.sqlite3");
        let before = fs::read(&path)?;
        let mut reader = ServiceRegistry::open_saved(directory.path())?;
        assert_eq!(reader.list(None, None, 16)?.projects.len(), 1);
        assert_eq!(reader.saved_request_epoch()?.0, namespace);
        assert!(reader.pause(registration.binding, true).is_err());
        drop(reader);
        assert_eq!(fs::read(&path)?, before);
        Connection::open(&path)?.pragma_update(None, "user_version", 1)?;
        let earlier = fs::read(&path)?;
        assert!(ServiceRegistry::open_saved(directory.path()).is_err());
        assert_eq!(fs::read(&path)?, earlier);
        Ok(())
    }
    #[test]
    fn retained_namespace_is_read_only_and_refuses_linked_ownership() -> Result<()> {
        let directory = tempfile::tempdir()?;
        assert!(retained_namespace(directory.path()).is_err());
        assert!(fs::read_dir(directory.path())?.next().is_none());
        let namespace = Incarnation::from_bytes([9; 16]);
        drop(ServiceRegistry::open(directory.path(), namespace)?);
        assert_eq!(retained_namespace(directory.path())?, namespace);
        let receipt = directory.path().join("service-1.4.owner.json");
        fs::hard_link(&receipt, directory.path().join("linked-owner"))?;
        assert!(retained_namespace(directory.path()).is_err());
        assert!(ServiceRegistry::open(directory.path(), namespace).is_err());
        Ok(())
    }
    fn project(name: &str) -> ProjectRegistration {
        ProjectRegistration::new(
            format!("/original/{name}"),
            "/derived/fixture".into(),
            name.into(),
        )
        .unwrap()
    }
    #[test]
    fn interrupted_owned_initialization_recovers_but_unknown_empty_files_are_preserved()
    -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().canonicalize()?;
        let first = Incarnation::from_bytes([1; 16]);
        owner(&root, false, first)?;
        fs::write(root.join("service-1.4.sqlite3"), [])?;
        let ledger = ServiceRegistry::open(&root, Incarnation::from_bytes([2; 16]))?;
        assert_eq!(ledger.incarnation()?, first);
        drop(ledger);
        let foreign = tempfile::tempdir()?;
        fs::write(foreign.path().join("service-1.4.sqlite3"), [])?;
        assert!(ServiceRegistry::open(foreign.path(), first).is_err());
        assert!(!foreign.path().join("service-1.4.owner.json").exists());
        assert_eq!(
            fs::metadata(foreign.path().join("service-1.4.sqlite3"))?.len(),
            0
        );
        Ok(())
    }
    #[test]
    fn completed_registry_loss_is_refused_without_recreating_metadata() -> Result<()> {
        for damage in ["missing", "empty", "requests", "projects"] {
            let directory = tempfile::tempdir()?;
            let instance = Incarnation::from_bytes([3; 16]);
            let mut registry = ServiceRegistry::open(directory.path(), instance)?;
            registry.register(&project("retained"))?;
            drop(registry);
            let path = directory.path().join("service-1.4.sqlite3");
            match damage {
                "missing" => fs::remove_file(&path)?,
                "empty" => fs::write(&path, [])?,
                "requests" => {
                    Connection::open(&path)?.execute_batch("DROP TABLE service_requests")?
                }
                "projects" => Connection::open(&path)?.execute_batch("DROP TABLE projects")?,
                _ => unreachable!(),
            }
            let before = fs::read(&path).ok();
            let receipt = fs::read(directory.path().join("service-1.4.owner.json"))?;
            assert!(
                ServiceRegistry::open(directory.path(), instance).is_err(),
                "{damage}"
            );
            assert_eq!(fs::read(&path).ok(), before, "{damage}");
            assert_eq!(
                fs::read(directory.path().join("service-1.4.owner.json"))?,
                receipt
            );
        }
        Ok(())
    }

    #[test]
    fn damaged_initialization_phase_does_not_allow_empty_ledger_recovery() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let instance = Incarnation::from_bytes([6; 16]);
        drop(ServiceRegistry::open(directory.path(), instance)?);
        let path = directory.path().join("service-1.4.owner.json");
        let mut receipt: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        receipt["ready"] = false.into();
        fs::write(&path, serde_json::to_vec(&receipt)?)?;
        fs::remove_file(directory.path().join("service-1.4.sqlite3"))?;
        assert!(ServiceRegistry::open(directory.path(), instance).is_err());
        assert!(!directory.path().join("service-1.4.sqlite3").exists());
        Ok(())
    }
    #[test]
    fn reopen_preserves_registrations_and_exclusive_ownership_advances_fencing() -> Result<()> {
        let root = tempfile::tempdir()?;
        let first = Incarnation::from_bytes([1; 16]);
        let registration = project("one");
        let mut ledger = ServiceRegistry::open(root.path(), first)?;
        ledger.register(&registration)?;
        let mut lease = ProjectLease::acquire(root.path(), registration.binding)?;
        assert_eq!(ledger.admit_worker(&mut lease)?, 1);
        assert!(ProjectLease::acquire(root.path(), registration.binding).is_err());
        assert!(ledger.admit_worker(&mut lease).is_err());
        drop(lease);
        drop(ledger);
        let mut ledger = ServiceRegistry::open(root.path(), Incarnation::from_bytes([2; 16]))?;
        assert_eq!(ledger.incarnation()?, first);
        assert_eq!(ledger.get(registration.binding)?.fencing_generation, 1);
        let mut lease = ProjectLease::acquire(root.path(), registration.binding)?;
        assert_eq!(ledger.admit_worker(&mut lease)?, 2);
        Ok(())
    }
    #[test]
    fn paged_registry_expires_on_mutation_and_rejects_rebound_or_foreign_state() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut ledger = ServiceRegistry::open(root.path(), Incarnation::from_bytes([1; 16]))?;
        let one = project("one");
        let two = project("two");
        ledger.register(&one)?;
        ledger.register(&two)?;
        let page = ledger.list(None, None, 1)?;
        assert!(page.after.is_some());
        assert_eq!(
            ledger
                .list(page.after, Some(page.revision), 1)?
                .projects
                .len(),
            1
        );
        ledger.pause(one.binding, true)?;
        assert!(ledger.list(page.after, Some(page.revision), 1).is_err());
        let mut rebound = one.clone();
        rebound.root = "/another/root".into();
        assert!(ledger.register(&rebound).is_err());
        assert_eq!(ledger.get(one.binding)?.registration, one);
        assert!(ledger.get(one.binding)?.paused);
        Ok(())
    }
    #[test]
    fn active_registration_clearing_tombstone_must_advance_registry_revision() -> Result<()> {
        let temporary = tempfile::tempdir()?;
        let base = temporary.path().canonicalize()?;
        let control = base.join("control");
        let source = base.join("source");
        let first_data = base.join("first-data");
        let second_data = base.join("second-data");
        for path in [&control, &source, &first_data, &second_data] {
            fs::create_dir(path)?;
        }
        let mut registry = ServiceRegistry::open(&control, Incarnation::from_bytes([61; 16]))?;
        let first = ProjectRegistration::new(
            source.to_str().unwrap().into(),
            first_data.to_str().unwrap().into(),
            "first".into(),
        )?;
        let second = ProjectRegistration::new(
            source.to_str().unwrap().into(),
            second_data.to_str().unwrap().into(),
            "second".into(),
        )?;
        registry.register(&first)?;
        registry.register(&second)?;
        let epoch = registry.get(second.binding)?.fencing_generation;
        // A real source disappearance may be processed for one collection before
        // its sibling; retirement consumes that source child's fenced observation.
        fs::remove_dir(&source)?;
        assert!(registry.retire_missing_source(second.binding, epoch, 0)?);
        assert!(registry.purge_removed_project_turn(second.binding)?);
        assert!(registry.source_was_removed(&first.root)?);
        let before = registry.list(None, None, 1)?.revision;
        fs::create_dir(&source)?;
        registry.register(&first)?;
        assert!(!registry.source_was_removed(&first.root)?);
        let after = registry.list(None, None, 1)?.revision;
        assert_eq!(
            after,
            before + 1,
            "removing root tombstone changed negative scope without exactly one revision"
        );
        registry.register(&first)?;
        assert_eq!(
            registry.list(None, None, 1)?.revision,
            after,
            "true idempotent registration must remain a no-op"
        );
        Ok(())
    }
}

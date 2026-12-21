// SPDX-License-Identifier: Apache-2.0
//! Empty-registry genesis: fresh setup writes the schema-15 catalog with
//! authority contract 1 in one owned transaction, then separately qualifies and
//! activates it. No registry is backed up, migrated or promoted. This never
//! grants access or scans sources.
use super::{registry_rows, upgrade};
use crate::service::{EmbeddingLease, ProjectLease, ServiceLease, SourceWatchLease};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::encoded_size,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const DATABASE: &str = "service-1.4.sqlite3";
const INTENT: &str = "index-catalog-genesis.json";
const MAX_RECEIPT_BYTES: usize = 16384;
const RECEIPT_SCHEMA: u32 = 4;

pub mod activation;
pub use activation::observe_authority_v1;
mod origin;
pub use origin::{ManagedGenesisOrigin, preflight_managed_origin};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenesisStage {
    Admitted,
    /// The inactive catalog with authority contract 1 is committed.
    Initialized,
    Qualified,
    Activating,
    Settled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenesisReceipt {
    pub schema: u32,
    pub root: PathBuf,
    pub namespace: Incarnation,
    pub operation: Incarnation,
    pub installer_identity: Sha256Digest,
    pub schema_digest: Sha256Digest,
    pub data_digest: Sha256Digest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinator_origin: Option<ManagedGenesisOrigin>,
    pub stage: GenesisStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority_v1: Option<activation::AuthorityV1ActivationRecord>,
}

/// Why no start can ever give this state its catalog. Every other failure of
/// genesis is an attempt that a later start can take up again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenesisRefused {
    /// The registry has rows or a history. An earlier service used it.
    Used,
    /// The saved intent has another form or names another directory.
    ForeignIntent,
    /// The saved intent is that of another operation or installer.
    AnotherOperation,
}
impl std::fmt::Display for GenesisRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Used => "genesis requires a registry that no service has used",
            Self::ForeignIntent => "foreign catalog genesis intent",
            Self::AnotherOperation => "genesis belongs to another operation or installer",
        })
    }
}
impl std::error::Error for GenesisRefused {}

impl GenesisReceipt {
    fn validate(&self, root: &Path) -> Result<()> {
        if let Some(origin) = &self.coordinator_origin {
            origin.require_binding(
                root,
                self.namespace,
                self.installer_identity,
                self.operation,
            )?;
        }
        ensure!(
            self.schema == RECEIPT_SCHEMA && self.root == root && root.is_absolute(),
            GenesisRefused::ForeignIntent
        );
        encoded_size(self, MAX_RECEIPT_BYTES)?;
        if let Some(record) = &self.authority_v1 {
            activation::validate_genesis_record(self, record)?;
        }
        ensure!(
            !matches!(
                self.stage,
                GenesisStage::Qualified | GenesisStage::Activating | GenesisStage::Settled
            ) || self.authority_v1.is_some(),
            "genesis authority-1 qualification missing"
        );
        Ok(())
    }

    fn same_intent(&self, other: &Self) -> bool {
        self.schema == other.schema
            && self.root == other.root
            && self.namespace == other.namespace
            && self.operation == other.operation
            && self.installer_identity == other.installer_identity
            && self.schema_digest == other.schema_digest
            && self.data_digest == other.data_digest
            && self.coordinator_origin == other.coordinator_origin
    }
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Positive native read of the exact completed managed operation. A saved
/// `Settled` label alone never permits normal service startup.
pub fn require_managed_settled(root: &Path, origin: &ManagedGenesisOrigin) -> Result<()> {
    let receipt = pending(root)?.context("managed catalog admission must be resumed")?;
    ensure!(
        receipt.coordinator_origin.as_ref() == Some(origin)
            && receipt.stage == GenesisStage::Settled,
        "managed catalog operation is not settled"
    );
    activation::validate_live_completed_genesis(root, &receipt)
}

/// Refuse a predecessor's pending in-place upgrade without opening its
/// journal or registry. An unclaimed journal is inert, and current Genesis
/// keeps its own admission and recovery path.
pub fn refuse_retired_upgrade(root: &Path) -> Result<()> {
    if !exists(&root.join("index-catalog-upgrade.json"))?
        || exists(&root.join(INTENT))?
        || !exists(&root.join("service-1.4.owner.json"))?
    {
        return Ok(());
    }
    let root = root.canonicalize()?;
    let owner = super::super::owner_record(&root, true, Incarnation::from_bytes([0; 16]))?;
    ensure!(
        owner.catalog_upgrade.is_none(),
        "index catalog upgrade is pending from an older AIRK installation. Run fresh setup and rebuild every index."
    );
    Ok(())
}

/// Read only the bounded saved intent. This neither acquires ownership nor
/// opens/initializes SQLite; callers still need the owned genesis adapter.
pub fn pending(root: &Path) -> Result<Option<GenesisReceipt>> {
    let root = root.canonicalize()?;
    let path = root.join(INTENT);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    crate::managed_collection::reject_file_aliases(&path, &metadata)?;
    ensure!(
        metadata.len() <= MAX_RECEIPT_BYTES as u64,
        "genesis intent exceeds bound"
    );
    // The intent of another registry format is never decoded.
    let database = root.join(DATABASE);
    if exists(&database)? {
        super::super::live_wal::mode(&database)?;
    }
    let file = fs::File::open(&path)?;
    crate::managed_collection::reject_file_aliases(&path, &file.metadata()?)?;
    let mut bytes = Vec::new();
    file.take(MAX_RECEIPT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_RECEIPT_BYTES,
        "genesis intent grew beyond bound"
    );
    // A receipt of another schema, such as one that recorded a backup, is never
    // decoded or resumed.
    #[derive(Deserialize)]
    struct Schema {
        schema: u32,
    }
    ensure!(
        serde_json::from_slice::<Schema>(&bytes)?.schema == RECEIPT_SCHEMA,
        GenesisRefused::ForeignIntent
    );
    let receipt: GenesisReceipt = serde_json::from_slice(&bytes)?;
    receipt.validate(&root)?;
    Ok(Some(receipt))
}

fn persist(receipt: &GenesisReceipt, initial: bool) -> Result<()> {
    receipt.validate(&receipt.root)?;
    ensure!(
        receipt.root.canonicalize()? == receipt.root,
        "redirected genesis root"
    );
    let path = receipt.root.join(INTENT);
    if !initial {
        let previous = pending(&receipt.root)?.context("genesis intent disappeared")?;
        ensure!(
            receipt.same_intent(&previous),
            "genesis intent was replaced"
        );
    }
    let mut temporary = tempfile::NamedTempFile::new_in(&receipt.root)?;
    temporary.write_all(&serde_json::to_vec(receipt)?)?;
    if initial {
        temporary.as_file().sync_all()?;
        temporary.persist_noclobber(path)?;
        crate::store_fs::sync_parent(&receipt.root)
    } else {
        crate::durability::persist_synced(temporary, &path)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GenesisAdmission {
    Fenced,
    Committed,
}

fn admission(root: &Path, receipt: &GenesisReceipt) -> Result<GenesisAdmission> {
    let owner = super::super::owner_record(root, true, receipt.namespace)?;
    ensure!(
        owner.ready && owner.incarnation == receipt.namespace,
        "genesis native owner identity changed"
    );
    if owner.catalog_upgrade == Some(receipt.operation) {
        return Ok(GenesisAdmission::Fenced);
    }
    if owner.catalog_upgrade.is_none()
        && matches!(
            receipt.stage,
            GenesisStage::Activating | GenesisStage::Settled
        )
    {
        activation::validate_completed_genesis(root, receipt)?;
        return Ok(GenesisAdmission::Committed);
    }
    anyhow::bail!("genesis admission fence changed")
}

fn require_fence(root: &Path, receipt: &GenesisReceipt) -> Result<()> {
    ensure!(
        admission(root, receipt)? == GenesisAdmission::Fenced,
        "genesis mutation/recovery requires its exact pending native fence"
    );
    Ok(())
}

fn refuse_overlays(root: &Path) -> Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        ensure!(
            !exists(&root.join(format!("{DATABASE}{suffix}")))?,
            "unrecovered genesis registry overlay"
        );
    }
    Ok(())
}

fn registry(root: &Path, write: bool) -> Result<Connection> {
    refuse_overlays(root)?;
    let path = upgrade::validate_registry_files(root)?;
    // The registry version is read from the header before SQLite opens the
    // file, so another schema is refused and left unchanged.
    super::super::live_wal::mode(&path)?;
    let connection = Connection::open_with_flags(
        path,
        if write {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        },
    )?;
    connection.busy_timeout(Duration::from_millis(100))?;
    connection.execute_batch("PRAGMA foreign_keys=ON; PRAGMA cache_size=-8192;")?;
    if write {
        connection.execute_batch("PRAGMA synchronous=FULL; PRAGMA max_page_count=8192;")?;
    } else {
        connection.execute_batch("PRAGMA query_only=ON;")?;
    }
    super::require_schema(&connection)?;
    Ok(connection)
}

/// An empty catalog is not inferred from an empty projects list: history,
/// requests, lifecycle changes and consumed AUTOINCREMENT sequences also refuse.
fn require_empty(connection: &Connection, namespace: Incarnation) -> Result<()> {
    for table in super::tables()? {
        if matches!(
            table,
            "service_meta"
                | "service_lifecycle_state"
                | "agent_availability_fence"
                | "index_catalog_meta"
        ) {
            continue;
        }
        let empty: bool = connection.query_row(
            &format!("SELECT NOT EXISTS(SELECT 1 FROM \"{table}\" LIMIT 1)"),
            [],
            |row| row.get(0),
        )?;
        ensure!(empty, GenesisRefused::Used);
    }
    let meta: (i64, String, i64, i64) = connection.query_row(
        "SELECT id,incarnation,revision,request_epoch FROM service_meta",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let lifecycle: (i64, i64, Option<String>, i64) = connection.query_row(
        "SELECT id,stopped,instance,keep_running FROM service_lifecycle_state",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let singleton_counts: (i64, i64) = connection.query_row(
        "SELECT (SELECT count(*) FROM service_meta),(SELECT count(*) FROM service_lifecycle_state)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let fence: (i64, i64) = connection.query_row(
        "SELECT count(*),coalesce(max(revision),0) FROM agent_availability_fence",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let sequences: i64 =
        connection.query_row("SELECT count(*) FROM sqlite_sequence", [], |row| row.get(0))?;
    ensure!(
        meta == (1, namespace.to_string(), 0, 0)
            && lifecycle == (1, 0, None, 1)
            && singleton_counts == (1, 1)
            && fence == (1, 1)
            && sequences == 0,
        GenesisRefused::Used
    );
    Ok(())
}

fn verify_source(connection: &Connection, receipt: &GenesisReceipt) -> Result<()> {
    super::validate_format(connection)?;
    ensure!(
        !super::admitted(connection)? && receipt.stage == GenesisStage::Admitted,
        "genesis requires its registry before catalog admission"
    );
    require_empty(connection, receipt.namespace)?;
    ensure!(
        super::schema_digest(connection)? == receipt.schema_digest
            && registry_rows::data_digest(connection)? == receipt.data_digest,
        "genesis source changed after admission"
    );
    Ok(())
}

/// Owns every native exclusion. Dropping this adapter does
/// not clear its durable admission fence. Ordinary runtime admission requires
/// the separate native producer qualification and authority-1 settlement.
pub struct CatalogGenesis {
    root: PathBuf,
    intent: GenesisReceipt,
    _workers: Vec<ProjectLease>,
    _watcher: SourceWatchLease,
    _embedding: EmbeddingLease,
    service: ServiceLease,
}

impl CatalogGenesis {
    pub fn begin(
        service: ServiceLease,
        installer: Sha256Digest,
        operation: Incarnation,
    ) -> Result<Self> {
        Self::begin_with_origin(service, installer, operation, None)
    }

    /// Native managed admission. Origin bytes identify the exact reservation;
    /// the caller still owns payload approval and actual process quiescence.
    pub fn begin_managed(service: ServiceLease, origin: &ManagedGenesisOrigin) -> Result<Self> {
        origin.require_binding(
            service.root(),
            origin.namespace,
            origin.installer_identity,
            origin.operation,
        )?;
        Self::begin_with_origin(
            service,
            origin.installer_identity,
            origin.operation,
            Some(origin.clone()),
        )
    }

    fn begin_with_origin(
        service: ServiceLease,
        installer: Sha256Digest,
        operation: Incarnation,
        coordinator_origin: Option<ManagedGenesisOrigin>,
    ) -> Result<Self> {
        let root = service.root().to_path_buf();
        ensure!(
            root.canonicalize()? == root,
            "redirected genesis control root"
        );
        let embedding = EmbeddingLease::acquire(&root)?;
        let watcher = SourceWatchLease::acquire(&root)?;
        let workers = upgrade::genesis_worker_leases(&root)?;
        let saved = pending(&root)?;
        let intent = if let Some(receipt) = saved {
            ensure!(
                receipt.operation == operation && receipt.installer_identity == installer,
                GenesisRefused::AnotherOperation
            );
            ensure!(
                receipt.coordinator_origin == coordinator_origin,
                "genesis coordinator origin changed"
            );
            receipt
        } else {
            // The registry version is read before anything else looks at the
            // registry files, so another schema is refused and left unchanged.
            let existing = exists(&root.join(DATABASE))?;
            if existing {
                super::super::live_wal::mode(&root.join(DATABASE))?;
            }
            refuse_overlays(&root)?;
            let registry = if existing {
                super::super::ServiceRegistry::open_saved(&root)?
            } else {
                // Existing ready/protected owner with a missing database refuses
                // inside the canonical initializer; it is never recreated here.
                super::super::ServiceRegistry::open(&root, operation)?
            };
            let namespace = registry.incarnation()?;
            if let Some(origin) = &coordinator_origin {
                origin.require_binding(&root, namespace, installer, operation)?;
            }
            super::validate_format(&registry.connection)?;
            ensure!(
                !super::admitted(&registry.connection)?,
                "fresh genesis refuses an existing catalog"
            );
            require_empty(&registry.connection, namespace)?;
            let owner = super::super::owner_record(&root, true, namespace)?;
            ensure!(
                owner.ready && owner.catalog_upgrade.is_none(),
                "unexplained genesis admission fence"
            );
            let receipt = GenesisReceipt {
                schema: RECEIPT_SCHEMA,
                root: root.clone(),
                namespace,
                operation,
                installer_identity: installer,
                schema_digest: super::schema_digest(&registry.connection)?,
                data_digest: registry_rows::data_digest(&registry.connection)?,
                coordinator_origin,
                stage: GenesisStage::Admitted,
                authority_v1: None,
            };
            persist(&receipt, true)?;
            receipt
        };
        let mut owner = super::super::owner_record(&root, true, intent.namespace)?;
        ensure!(
            owner.ready && owner.incarnation == intent.namespace,
            "genesis namespace changed"
        );
        if owner.catalog_upgrade.is_none() && intent.stage == GenesisStage::Admitted {
            let read = registry(&root, false)?;
            verify_source(&read, &intent)?;
            owner.catalog_upgrade = Some(intent.operation);
            owner.complete(&root)?;
        }
        if admission(&root, &intent)? == GenesisAdmission::Fenced {
            activation::recover_genesis(&root, &intent)?;
        }
        let result = Self {
            root,
            intent,
            _workers: workers,
            _watcher: watcher,
            _embedding: embedding,
            service,
        };
        result.validate_current()?;
        Ok(result)
    }

    pub fn receipt(&self) -> Result<GenesisReceipt> {
        let receipt = pending(&self.root)?.context("genesis intent missing")?;
        ensure!(receipt.same_intent(&self.intent), "genesis intent changed");
        admission(&self.root, &receipt)?;
        Ok(receipt)
    }

    fn validate_current(&self) -> Result<()> {
        let receipt = self.receipt()?;
        if receipt.stage != GenesisStage::Admitted {
            return activation::validate_owned_genesis(&self.root, &receipt);
        }
        let read = registry(&self.root, false)?;
        if super::admitted(&read)? {
            // Committed before the stage was saved.
            activation::verify_fresh_inactive(&read, &receipt)?;
        } else {
            verify_source(&read, &receipt)?;
        }
        Ok(())
    }

    /// Write the inactive schema-15 catalog with authority contract 1 in one
    /// transaction under the exact fence. Resuming after the commit only saves
    /// the stage.
    pub fn initialize(&mut self) -> Result<GenesisReceipt> {
        ensure!(
            super::capabilities().supports(airk_core::index_catalog::REGISTRY_SCHEMA, 1, 0),
            "native authority contract 1 is not qualified"
        );
        self.initialize_at(|_, _| Ok(()))
    }

    fn initialize_at(
        &mut self,
        mut checkpoint: impl FnMut(&Connection, &str) -> Result<()>,
    ) -> Result<GenesisReceipt> {
        self.validate_current()?;
        let mut receipt = self.receipt()?;
        if receipt.stage != GenesisStage::Admitted {
            return Ok(receipt);
        }
        let read = registry(&self.root, false)?;
        let committed = super::admitted(&read)?;
        drop(read);
        if !committed {
            crate::capacity::require_growth(&self.root, super::super::MAX_DATABASE_BYTES)?;
            let mut write = registry(&self.root, true)?;
            checkpoint(&write, "before_transaction")?;
            let tx = write.transaction_with_behavior(TransactionBehavior::Immediate)?;
            require_fence(&self.root, &receipt)?;
            verify_source(&tx, &receipt)?;
            tx.execute(
                "INSERT INTO index_catalog_meta VALUES(1,?1,0,0,1,0,?2,?3,?4)",
                params![
                    i64::try_from(
                        airk_core::index_catalog::CatalogRevision::INITIAL
                            .next()?
                            .get()
                    )?,
                    receipt.operation.to_string(),
                    receipt.schema_digest.to_string(),
                    receipt.data_digest.to_string()
                ],
            )?;
            checkpoint(&tx, "before_commit")?;
            require_fence(&self.root, &receipt)?;
            activation::verify_fresh_inactive(&tx, &receipt)?;
            tx.commit()?;
            checkpoint(&write, "after_commit")?;
        }
        receipt.stage = GenesisStage::Initialized;
        persist(&receipt, false)?;
        Ok(receipt)
    }

    /// This transfers only process ownership. Any pending fence remains
    /// authoritative; ordinary supervisors and connections require completed
    /// candidate readiness, authority activation and durable settlement.
    pub fn into_service_lease(self) -> ServiceLease {
        self.service
    }
}

#[cfg(test)]
pub(super) mod tests;

#[cfg(test)]
mod managed_tests;

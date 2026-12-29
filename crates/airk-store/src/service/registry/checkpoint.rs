// SPDX-License-Identifier: Apache-2.0
//! Read-only references to committed native state, not a second recovery store.
//! The installer establishes writer exclusion separately before a final capture.
use super::{ServiceRegistry, catalog};
use airk_core::{
    identity::{Incarnation, Sha256Digest, framed_digest},
    service::{JobRecord, JobState, ProjectBinding, ProjectRegistration},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, types::ValueRef};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const MAX_SNAPSHOT_BYTES: usize = 448 * 1024;
const MAX_TABLES: usize = 128;
pub(crate) const MAX_ROWS: usize = 32_768;
const MAX_ROW_BYTES: usize = 65_536;

/// Capacity refusal means no complete checkpoint was produced. It is not retry
/// permission and must be surfaced before stopping a predecessor when possible.
#[derive(Debug)]
pub struct CheckpointLimit(pub &'static str);
impl std::fmt::Display for CheckpointLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "checkpoint_complete_roster_limit: {}", self.0)
    }
}
impl std::error::Error for CheckpointLimit {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCheckpoint {
    pub name: String,
    pub schema_digest: Sha256Digest,
    /// Physical ownership and cached telemetry are not restart-restorable state.
    pub ephemeral_or_observation_only: bool,
    pub rows: Option<usize>,
    /// Digest of every complete, type-tagged row, sorted by its canonical digest.
    pub rows_digest: Option<Sha256Digest>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestCheckpoint {
    pub namespace: Incarnation,
    pub epoch: u64,
    pub nonce: Incarnation,
    pub caller: Incarnation,
    pub job: Sha256Digest,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobCheckpoint {
    pub record: JobRecord,
    pub configuration_digest: Option<Sha256Digest>,
    pub original_engine: Option<Sha256Digest>,
    pub configuration_kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnfinishedWork {
    pub owner: String,
    pub id: String,
    pub kind: String,
    pub state: String,
    pub original_engine: Option<Sha256Digest>,
    pub payload_digest: Option<Sha256Digest>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetainedIntentDisposition {
    /// New work is admitted only by its ordinary native owner after commit.
    /// No accepted request or old engine authority is transferred.
    OrdinaryAdmissionAfterCommit,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum PublicationState {
    NotInitialized,
    UnavailableStorage,
    Empty,
    Current {
        head: crate::current::CurrentHead,
        token: crate::current::CurrentToken,
    },
    Legacy {
        revision: crate::PersistentRevision,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationCheckpoint {
    pub binding: airk_core::service::ProjectBinding,
    pub registered: bool,
    pub publication: PublicationState,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogIndexCheckpoint {
    pub id: airk_core::index_catalog::IndexId,
    pub binding: airk_core::service::ProjectBinding,
    pub retired: bool,
    pub source_import_state: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointSnapshot {
    pub schema: u32,
    pub control: PathBuf,
    /// None explicitly identifies an absent, never-initialized registry.
    pub registry_schema: Option<u32>,
    pub namespace: Option<Incarnation>,
    pub catalog_state: Option<catalog::CatalogState>,
    pub project_bindings: Vec<airk_core::service::ProjectBinding>,
    pub publications: Vec<PublicationCheckpoint>,
    pub indexes: Vec<CatalogIndexCheckpoint>,
    pub tables: Vec<TableCheckpoint>,
    /// Schema 1 expands all history; schema 2 expands only pending/running jobs.
    /// Complete history remains authenticated by the table commitments.
    pub jobs: Vec<JobCheckpoint>,
    /// Schema 2 expands only requests attached to the expanded accepted jobs.
    pub requests: Vec<RequestCheckpoint>,
    pub unfinished: Vec<UnfinishedWork>,
    pub retained_intent_contract: u32,
    pub retained_intent_disposition: RetainedIntentDisposition,
    pub retained_intents: Vec<UnfinishedWork>,
    pub complete: bool,
}
impl CheckpointSnapshot {
    pub fn digest(&self) -> Result<Sha256Digest> {
        let bytes = serde_json::to_vec(self)?;
        ensure!(
            bytes.len() <= MAX_SNAPSHOT_BYTES,
            CheckpointLimit("serialized snapshot")
        );
        Ok(framed_digest(b"airk/checkpoint-native-state/1", &[&bytes]))
    }
    /// No engine migration adapter is implicit. Original accepted requests,
    /// configuration and receipts are retained byte-for-byte by their owners.
    pub fn require_compatible(
        &self,
        predecessor_engine: Option<Sha256Digest>,
        candidate_engine: Sha256Digest,
    ) -> Result<()> {
        ensure!(
            matches!(self.schema, 1 | 2) && self.complete,
            "incomplete checkpoint snapshot"
        );
        self.digest()?;
        self.require_work_compatible(predecessor_engine, candidate_engine)
    }

    fn require_work_compatible(
        &self,
        predecessor_engine: Option<Sha256Digest>,
        candidate_engine: Sha256Digest,
    ) -> Result<()> {
        self.require_retained_intents()?;
        ensure!(
            predecessor_engine == Some(candidate_engine) || self.unfinished.is_empty(),
            "checkpoint_job_compatibility_blocked: {} unfinished accepted operations require completion under their original engine or explicit reviewed recovery; no automatic engine adapter is installed",
            self.unfinished.len()
        );
        Ok(())
    }

    fn require_retained_intents(&self) -> Result<()> {
        ensure!(
            self.retained_intent_contract == 1
                && self.retained_intents.iter().all(|intent| {
                    intent.original_engine.is_none()
                        && intent.state == "pending"
                        && intent.payload_digest.is_some()
                        && intent
                            .id
                            .parse::<airk_core::service::ProjectBinding>()
                            .is_ok()
                        && matches!(
                            (intent.owner.as_str(), intent.kind.as_str()),
                            ("service_background", "source_update")
                                | ("service_watch", "source_reconciliation")
                        )
                }),
            "unsupported checkpoint desired-state intent contract"
        );
        Ok(())
    }
}

/// One stable registry read transaction and pinned metadata-only collection reads;
/// never initializes or migrates a registry/index, reads source files, grants
/// work or claims writer quiescence. Final capture requires external exclusion.
pub fn snapshot(control: &Path) -> Result<CheckpointSnapshot> {
    snapshot_for_schema(control, 2)
}

/// Reobserve immutable predecessor packets and interrupted journals without
/// changing their original encoding or digest. New captures use schema 2.
pub fn snapshot_for_schema(control: &Path, schema: u32) -> Result<CheckpointSnapshot> {
    ensure!(
        matches!(schema, 1 | 2),
        "unsupported checkpoint snapshot schema"
    );
    snapshot_with_publications(control, true, schema)
}

/// Early complete registry-capacity observation while accepted index writers
/// may still run. It returns no partial checkpoint and opens no collection.
/// The 4 KiB/publication reserve is an estimate: the actual full manifest bound
/// must still pass after durable worker acknowledgment and before old-owner stop.
pub fn preflight_capacity(control: &Path) -> Result<()> {
    preflight_snapshot(control).map(|_| ())
}

/// Registry-only live observation. This cannot be serialized or used as a final
/// checkpoint: collection publications have not been inspected or fenced.
pub struct PreflightSnapshot(CheckpointSnapshot);

impl PreflightSnapshot {
    pub fn require_compatible(
        &self,
        predecessor_engine: Option<Sha256Digest>,
        candidate_engine: Sha256Digest,
    ) -> Result<()> {
        self.0
            .require_work_compatible(predecessor_engine, candidate_engine)
    }
}

/// Observe capacity and accepted-work compatibility without opening collections
/// still owned by the running predecessor. Final capture remains mandatory.
pub fn preflight_snapshot(control: &Path) -> Result<PreflightSnapshot> {
    let state = snapshot_with_publications(control, false, 2)?;
    let bytes = serde_json::to_vec(&state)?.len();
    let reserve = state
        .project_bindings
        .len()
        .checked_mul(4096)
        .and_then(|reserve| reserve.checked_add(bytes))
        .ok_or(CheckpointLimit("estimated publication metadata"))?;
    ensure!(
        reserve <= MAX_SNAPSHOT_BYTES,
        CheckpointLimit("estimated publication metadata")
    );
    Ok(PreflightSnapshot(state))
}

/// Retry only an observation against native lease or SQLite read contention.
/// Size limits, incomplete publication phases, corruption and I/O failures do
/// not gain retry permission from text that happens to contain "busy".
pub fn is_read_contention(error: &anyhow::Error) -> bool {
    super::is_read_contention(error)
        || matches!(
            error.downcast_ref::<std::fs::TryLockError>(),
            Some(std::fs::TryLockError::WouldBlock)
        )
}

fn snapshot_with_publications(
    control: &Path,
    publications: bool,
    schema: u32,
) -> Result<CheckpointSnapshot> {
    let control = control.canonicalize()?;
    let mut result = CheckpointSnapshot {
        schema,
        control: control.clone(),
        registry_schema: None,
        namespace: None,
        catalog_state: None,
        project_bindings: vec![],
        publications: vec![],
        indexes: vec![],
        tables: vec![],
        jobs: vec![],
        requests: vec![],
        unfinished: vec![],
        retained_intent_contract: 1,
        retained_intent_disposition: RetainedIntentDisposition::OrdinaryAdmissionAfterCommit,
        retained_intents: vec![],
        complete: publications,
    };
    let database = control.join("service-1.4.sqlite3");
    if !database.try_exists()? {
        for name in [
            "service-1.4.owner.json",
            "service-1.4.sqlite3-wal",
            "service-1.4.sqlite3-shm",
            "service-1.4.sqlite3-journal",
        ] {
            ensure!(
                !control.join(name).try_exists()?,
                "checkpoint registry missing with retained native state"
            );
        }
        result.digest()?;
        return Ok(result);
    }
    let until = super::scope::scope_now() + Duration::from_secs(5);
    let _busy = super::scope::busy_scope(Some(until), None);
    let registry = ServiceRegistry::open_saved_before(&control, Some(until))?;
    let tx = registry.connection.unchecked_transaction()?;
    let connection: &Connection = &tx;
    result.registry_schema = Some(airk_core::index_catalog::REGISTRY_SCHEMA);
    result.namespace = Some(registry.incarnation()?);
    result.catalog_state = registry.catalog_state()?;
    result.project_bindings = registry.bindings()?;
    let mut statement = connection
        .prepare("SELECT name,sql FROM sqlite_schema WHERE type='table' ORDER BY name LIMIT 129")?;
    let tables = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    ensure!(tables.len() <= MAX_TABLES, CheckpointLimit("table count"));
    let mut total_rows = 0;
    for (name, ddl) in tables {
        super::scope::scope_remaining(Some(until))
            .map_err(|_| CheckpointLimit("observation deadline"))?;
        ensure!(
            !name.is_empty()
                && name.len() <= 128
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "invalid checkpoint native table name"
        );
        ensure!(ddl.len() <= MAX_ROW_BYTES, CheckpointLimit("table schema"));
        if matches!(
            name.as_str(),
            "service_progress" | "service_inspections" | "service_events" | "sqlite_sequence"
        ) {
            result.tables.push(TableCheckpoint {
                name,
                schema_digest: framed_digest(b"airk/checkpoint-native-ddl/1", &[ddl.as_bytes()]),
                ephemeral_or_observation_only: true,
                rows: None,
                rows_digest: None,
            });
            continue;
        }
        let mut statement =
            connection.prepare(&format!("SELECT * FROM \"{name}\" LIMIT {}", MAX_ROWS + 1))?;
        let columns = statement.column_count();
        ensure!(columns <= 64, CheckpointLimit("table column count"));
        let mut rows = statement.query([])?;
        let mut hashes = Vec::new();
        while let Some(row) = rows.next()? {
            total_rows += 1;
            ensure!(
                total_rows <= MAX_ROWS,
                CheckpointLimit("complete native row count")
            );
            super::scope::scope_remaining(Some(until))
                .map_err(|_| CheckpointLimit("observation deadline"))?;
            let mut bytes = Vec::new();
            for index in 0..columns {
                let (tag, value) = match row.get_ref(index)? {
                    ValueRef::Null => (0, vec![]),
                    ValueRef::Integer(value) => (1, value.to_le_bytes().to_vec()),
                    ValueRef::Real(value) => (2, value.to_bits().to_le_bytes().to_vec()),
                    ValueRef::Text(value) => (3, value.to_vec()),
                    ValueRef::Blob(value) => (4, value.to_vec()),
                };
                ensure!(
                    bytes.len() + value.len() + 9 <= MAX_ROW_BYTES,
                    CheckpointLimit("complete row bytes")
                );
                bytes.push(tag);
                bytes.extend_from_slice(&(value.len() as u64).to_le_bytes());
                bytes.extend(value);
            }
            hashes.push(framed_digest(b"airk/checkpoint-native-row/1", &[&bytes]).to_string());
        }
        hashes.sort();
        result.tables.push(TableCheckpoint {
            name,
            schema_digest: framed_digest(b"airk/checkpoint-native-ddl/1", &[ddl.as_bytes()]),
            ephemeral_or_observation_only: false,
            rows: Some(hashes.len()),
            rows_digest: Some(framed_digest(
                b"airk/checkpoint-native-table/1",
                &[&serde_json::to_vec(&hashes)?],
            )),
        });
    }
    capture_jobs(&registry, &mut result)?;
    capture_requests(connection, &mut result)?;
    capture_other_work(connection, &mut result)?;
    result.indexes = capture_indexes(connection, &result.project_bindings)?;
    if publications {
        result.publications = capture_publications(
            &registry,
            &result.project_bindings,
            &result.indexes,
            until,
            Formats::AsSaved,
        )?;
    }
    super::scope::scope_remaining(Some(until))
        .map_err(|_| CheckpointLimit("observation deadline"))?;
    tx.commit()?;
    result.digest()?;
    Ok(result)
}

/// A registered index whose storage directory was absent during setup review.
#[derive(Debug)]
pub struct UnavailablePublication {
    pub name: String,
    pub binding: ProjectBinding,
    pub storage: PathBuf,
    pub can_rebuild: bool,
}

/// A registered index in an older format. Only an explicit rebuild uses it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OldPublication {
    pub name: String,
    pub binding: ProjectBinding,
}

/// A registered index whose stored files are corrupted or unreadable and can be rebuilt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadablePublication {
    pub name: String,
    pub binding: ProjectBinding,
    pub storage: PathBuf,
    pub reason: String,
}

/// What the retained indexes of a stopped service look like.
#[derive(Debug, Default)]
pub struct RetainedPublications {
    pub unavailable: Vec<UnavailablePublication>,
    pub unreadable: Vec<UnreadablePublication>,
    pub old_format: Vec<OldPublication>,
    /// Absent publications whose first source job failed and has no normal job pending.
    pub never_indexed: Vec<String>,
}

/// How a publication reader treats an index that this build cannot read.
enum Formats<'a> {
    /// A checkpoint records the publication as it is saved.
    AsSaved,
    /// An upgrade refuses it.
    Current,
    /// Kept data lists older formats; damage still refuses.
    ListOld(&'a mut Vec<ProjectBinding>),
    /// Setup repair/recovery lists older formats and damaged/corrupted indexes
    /// for rebuild while continuing to refuse future schemas, locks, permissions,
    /// symlinks, and foreign ownership.
    Recoverable {
        old: &'a mut Vec<ProjectBinding>,
        unreadable: &'a mut Vec<(ProjectBinding, String)>,
    },
}

impl Formats<'_> {
    fn verify(&self) -> bool {
        !matches!(self, Self::AsSaved)
    }
}

/// Check installed collection formats with the same pinned, read-only readers
/// used for checkpoint publications. Report absent storage without opening
/// source or creating collections.
pub fn verify_retained_publication_formats(control: &Path) -> Result<Vec<UnavailablePublication>> {
    retained_publications(control, false, false).map(|found| found.unavailable)
}

/// [`verify_retained_publication_formats`] for data that an uninstall kept: an
/// index in an older format is listed, because its folder can be indexed again.
pub fn inspect_kept_publications(control: &Path) -> Result<RetainedPublications> {
    retained_publications(control, true, false)
}

/// Inspect retained publications for Setup recovery/repair: missing, older-format,
/// and corrupted/unreadable indexes are collected for rebuild while healthy
/// indexes stay untouched and permission/lock/future-schema errors still refuse.
pub fn inspect_recoverable_publications(control: &Path) -> Result<RetainedPublications> {
    inspect_recoverable_publications_before(control, retained_publication_deadline())
}

/// One budget for a retained-state observation, including any caller retries.
pub fn retained_publication_deadline() -> Instant {
    super::scope::scope_now() + Duration::from_secs(5)
}

/// Inspect recoverable publications without extending the caller's read budget.
pub fn inspect_recoverable_publications_before(
    control: &Path,
    until: Instant,
) -> Result<RetainedPublications> {
    retained_publications_before(control, true, true, until)
}

/// Check whether a subsequent read ran out of time under the same deadline.
pub fn retained_observation_expired(error: &anyhow::Error) -> bool {
    error.is::<super::scope::SavedScopeExpired>()
        || matches!(
            error.downcast_ref::<CheckpointLimit>(),
            Some(CheckpointLimit("publication observation deadline"))
        )
}

fn retained_publications(
    control: &Path,
    list_old: bool,
    allow_unreadable: bool,
) -> Result<RetainedPublications> {
    retained_publications_before(
        control,
        list_old,
        allow_unreadable,
        retained_publication_deadline(),
    )
}

fn retained_publications_before(
    control: &Path,
    list_old: bool,
    allow_unreadable: bool,
    until: Instant,
) -> Result<RetainedPublications> {
    if !control.join("service-1.4.sqlite3").try_exists()? {
        ensure!(
            !control.join("index-catalog-genesis.json").try_exists()?,
            "retained catalog registry is missing"
        );
        return Ok(RetainedPublications::default());
    }
    ServiceRegistry::with_saved_before(control, Some(until), None, |registry| {
        let tx = registry.connection.unchecked_transaction()?;
        ensure!(
            registry
                .catalog_state()?
                .is_some_and(|state| state.activated),
            "the existing registry has no activated index catalog"
        );
        let bindings = registry.bindings()?;
        let indexes = capture_indexes(&tx, &bindings)?;
        let mut old = Vec::new();
        let mut unreadable_raw = Vec::new();
        let formats = if allow_unreadable {
            Formats::Recoverable {
                old: &mut old,
                unreadable: &mut unreadable_raw,
            }
        } else if list_old {
            Formats::ListOld(&mut old)
        } else {
            Formats::Current
        };
        let observations = capture_publications(registry, &bindings, &indexes, until, formats)?;
        let mut unavailable = Vec::new();
        let mut never_indexed = Vec::new();
        for row in observations {
            let active = indexes
                .iter()
                .find(|index| index.binding == row.binding && !index.retired);
            if (row.registered || active.is_some())
                && matches!(row.publication, PublicationState::UnavailableStorage)
            {
                let registration = registry.retained_project(row.binding)?.registration;
                // A missing database or active slot can leave a usable collection owner
                // and settings behind. The whole-folder proof is only for lost storage.
                let whole_storage_missing =
                    crate::service::collection::Collection::missing_rebuild_storage(&registration)?;
                unavailable.push(UnavailablePublication {
                    name: publication_name(registry, &registration, active)?,
                    binding: row.binding,
                    can_rebuild: !whole_storage_missing
                        || registry.can_restore_missing_index(&registration),
                    storage: Path::new(&registration.data_root)
                        .join("collections-1.4")
                        .join(&registration.collection),
                });
            } else if allow_unreadable
                && (row.registered || active.is_some())
                && matches!(row.publication, PublicationState::NotInitialized)
                && active.is_none_or(|index| index.source_import_state != "pending_metadata")
                && first_source_pass_failed(registry, row.binding)?
                && !first_pass_work_expected(registry, row.binding)?
            {
                let registration = registry.retained_project(row.binding)?.registration;
                never_indexed.push(publication_name(registry, &registration, active)?);
            }
        }
        let unreadable = unreadable_raw
            .into_iter()
            .map(|(binding, reason)| {
                let registration = registry.retained_project(binding)?.registration;
                let active = indexes
                    .iter()
                    .find(|index| index.binding == binding && !index.retired);
                Ok(UnreadablePublication {
                    name: publication_name(registry, &registration, active)?,
                    binding,
                    storage: Path::new(&registration.data_root)
                        .join("collections-1.4")
                        .join(&registration.collection),
                    reason,
                })
            })
            .collect::<Result<_>>()?;
        let old_format = old
            .into_iter()
            .map(|binding| {
                let registration = registry.retained_project(binding)?.registration;
                let active = indexes
                    .iter()
                    .find(|index| index.binding == binding && !index.retired);
                Ok(OldPublication {
                    name: publication_name(registry, &registration, active)?,
                    binding,
                })
            })
            .collect::<Result<_>>()?;
        tx.commit()?;
        Ok(RetainedPublications {
            unavailable,
            unreadable,
            old_format,
            never_indexed,
        })
    })
}

fn capture_indexes(
    connection: &Connection,
    bindings: &[ProjectBinding],
) -> Result<Vec<CatalogIndexCheckpoint>> {
    let mut indexes = Vec::new();
    let mut statement = connection.prepare(
        "SELECT id,legacy_binding,tombstone,source_import_state FROM index_definitions ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        ensure!(
            indexes.len() < airk_core::index_catalog::MAX_DEFINITIONS,
            CheckpointLimit("catalog index count")
        );
        let index = CatalogIndexCheckpoint {
            id: row.get::<_, String>(0)?.parse()?,
            binding: row.get::<_, String>(1)?.parse()?,
            retired: row.get(2)?,
            source_import_state: row.get(3)?,
        };
        ensure!(
            bindings.contains(&index.binding),
            "checkpoint catalog index retained backing is missing"
        );
        indexes.push(index);
    }
    Ok(indexes)
}

fn capture_publications(
    registry: &ServiceRegistry,
    bindings: &[ProjectBinding],
    indexes: &[CatalogIndexCheckpoint],
    until: Instant,
    mut formats: Formats<'_>,
) -> Result<Vec<PublicationCheckpoint>> {
    let verify_current = formats.verify();
    let mut publications = Vec::new();
    for binding in bindings {
        super::scope::scope_remaining(Some(until))
            .map_err(|_| CheckpointLimit("publication observation deadline"))?;
        let registration = registry.retained_project(*binding)?.registration;
        let registered = registry.is_registered(*binding)?;
        let active_index = indexes
            .iter()
            .find(|index| index.binding == *binding && !index.retired);
        let publication = if !registered && active_index.is_none() {
            // A retired backing can retain its owner and exclusion files even
            // after the publication is gone. The registry still owns its
            // metadata, but there is no live publication to inspect.
            PublicationState::UnavailableStorage
        } else {
            let captured = match capture_publication(
                registry,
                &registration,
                active_index,
                verify_current,
                until,
            ) {
                Err(error) if is_read_contention(&error) => Err(error),
                Err(error) if error.is::<crate::index::IncompatibleIndex>() => match &mut formats {
                    Formats::ListOld(old) => {
                        old.push(*binding);
                        Ok(PublicationState::Empty)
                    }
                    Formats::Recoverable { old, .. } => {
                        match publication_has_future_schema(&registration, until) {
                            Ok(true) => Err(error),
                            Ok(false) => {
                                old.push(*binding);
                                Ok(PublicationState::Empty)
                            }
                            Err(error) if is_read_contention(&error) => Err(error),
                            Err(error) => return Err(error),
                        }
                    }
                    Formats::AsSaved | Formats::Current => Err(error),
                },
                Err(error) if crate::index::is_corrupt_index_error(&error) => {
                    if let Formats::Recoverable { unreadable, .. } = &mut formats {
                        unreadable.push((*binding, format!("{error:#}")));
                        Ok(PublicationState::Empty)
                    } else {
                        Err(error)
                    }
                }
                captured => captured,
            };
            let captured = match captured {
                Err(error) if is_read_contention(&error) => {
                    let name = publication_name(registry, &registration, active_index)
                        .unwrap_or_else(|_| registration.collection.clone());
                    return Err(error.context(RetainedIndexBusy(name)));
                }
                captured => captured,
            };
            captured.with_context(|| {
                let name = publication_name(registry, &registration, active_index)
                    .unwrap_or_else(|_| registration.collection.clone());
                match active_index.filter(|_| verify_current) {
                    Some(index) => format!(
                        "retained index {name:?} ({binding}) has unverified storage; restore its storage or run airk folder remove {}",
                        index.id
                    ),
                    None => format!("retained index {name:?} ({binding})"),
                }
            })?
        };
        publications.push(PublicationCheckpoint {
            binding: *binding,
            registered,
            publication,
        });
    }
    Ok(publications)
}

#[derive(Debug)]
struct RetainedIndexBusy(String);

impl std::fmt::Display for RetainedIndexBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AIRK is using index {:?}", self.0)
    }
}

impl std::error::Error for RetainedIndexBusy {}

/// Return the observed index name when native read contention identifies one.
pub fn busy_retained_index(error: &anyhow::Error) -> Option<&str> {
    error
        .downcast_ref::<RetainedIndexBusy>()
        .map(|busy| busy.0.as_str())
}

fn publication_has_future_schema(
    registration: &ProjectRegistration,
    until: Instant,
) -> Result<bool> {
    let data = Path::new(&registration.data_root);
    let collection = crate::service::collection::Collection::existing(
        data,
        &registration.root,
        &registration.collection,
    )?;
    let Some(selected) = collection.select_existing_for_setup(until)? else {
        return Ok(false);
    };
    let database = selected.store.directory().join(crate::index::DATABASE_FILE);
    if !database.try_exists()? {
        return Ok(false);
    }
    crate::index::is_future_version(&database)
}

fn publication_name(
    registry: &ServiceRegistry,
    registration: &ProjectRegistration,
    active: Option<&CatalogIndexCheckpoint>,
) -> Result<String> {
    match active {
        Some(index) => Ok(registry.connection.query_row(
            "SELECT name FROM index_definitions WHERE id=?1",
            [index.id.to_string()],
            |row| row.get(0),
        )?),
        None => Ok(registration.collection.clone()),
    }
}

fn absent_storage_directory(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error).with_context(|| format!("could not inspect {}", path.display())),
        Ok(metadata) => {
            ensure!(
                metadata.is_dir() && !metadata.file_type().is_symlink(),
                "invalid index storage directory {}",
                path.display()
            );
            Ok(false)
        }
    }
}

/// A terminal failed first Index receipt identifies a folder that went through
/// normal initial indexing. Missing or pruned history is insufficient proof.
fn first_source_pass_failed(registry: &ServiceRegistry, binding: ProjectBinding) -> Result<bool> {
    Ok(registry.connection.query_row(
        "SELECT coalesce((
            SELECT j.kind='index' AND j.state='failed'
            FROM service_jobs j JOIN service_job_source s ON s.job=j.id
            WHERE j.project=?1 ORDER BY j.seq LIMIT 1
         ),0)
         AND NOT EXISTS(SELECT 1 FROM service_watch WHERE project=?1
                        AND (indexed>0 OR last_reconciled_ms IS NOT NULL))
         AND NOT EXISTS(SELECT 1 FROM service_jobs j JOIN service_job_source s ON s.job=j.id
                        WHERE j.project=?1 AND j.state='succeeded')",
        [binding.to_string()],
        |row| row.get(0),
    )?)
}

fn first_pass_work_expected(registry: &ServiceRegistry, binding: ProjectBinding) -> Result<bool> {
    let waiting: bool = registry.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM service_jobs WHERE project=?1 AND state IN('pending','running'))",
        [binding.to_string()],
        |row| row.get(0),
    )?;
    if waiting || registry.project_setup_pending(binding)? {
        return Ok(true);
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    Ok(super::watch::automatic_source_candidate(
        &registry.connection,
        binding,
        u64::try_from(now_ms)?,
        None,
    )?
    .is_some())
}

/// A worker can open a slot's gates before it reads any source. Only the
/// durable database owner record proves that a slot once held an index.
fn no_index_owner_records(logical: &Path) -> Result<bool> {
    let slots = logical.join("incarnations");
    if absent_storage_directory(logical)? {
        return Ok(false);
    }
    if absent_storage_directory(&slots)? {
        return Ok(true);
    }
    for entry in std::fs::read_dir(&slots)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_file() {
            continue;
        }
        ensure!(
            kind.is_dir(),
            "invalid index slot {}",
            entry.path().display()
        );
        match std::fs::symlink_metadata(entry.path().join(crate::current::OWNER_FILE)) {
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(true)
}

fn missing_publication(
    registry: &ServiceRegistry,
    binding: ProjectBinding,
    logical: &Path,
    pending: PublicationState,
    setup_review: bool,
) -> Result<PublicationState> {
    if registry.project_setup_pending(binding)? {
        return Ok(pending);
    }
    if setup_review
        && first_source_pass_failed(registry, binding)?
        && no_index_owner_records(logical)?
    {
        return Ok(PublicationState::NotInitialized);
    }
    Ok(PublicationState::UnavailableStorage)
}

fn capture_publication(
    registry: &ServiceRegistry,
    registration: &ProjectRegistration,
    active_index: Option<&CatalogIndexCheckpoint>,
    verify_current: bool,
    until: Instant,
) -> Result<PublicationState> {
    let binding = registration.binding;
    let data = Path::new(&registration.data_root);
    let logical = data.join("collections-1.4").join(&registration.collection);
    let pending_adoption = active_index
        .is_some_and(|index| index.source_import_state == "pending_metadata")
        && catalog::setup::uninitialized_legacy_adoption(registry, registration)?;
    let publication = if pending_adoption {
        PublicationState::NotInitialized
    } else if absent_storage_directory(data)? || absent_storage_directory(&logical)? {
        missing_publication(
            registry,
            binding,
            &logical,
            PublicationState::NotInitialized,
            false,
        )?
    } else if verify_current
        && crate::service::collection::Collection::missing_rebuild_storage(registration)?
    {
        missing_publication(
            registry,
            binding,
            &logical,
            PublicationState::NotInitialized,
            true,
        )?
    } else {
        let collection = crate::service::collection::Collection::existing(
            data,
            &registration.root,
            &registration.collection,
        )?;
        // Both manifest and object gates already exist. No create/open of
        // a writable index and no model/source provisioning is permitted.
        let selected = if verify_current {
            let Some(selected) = collection.select_existing_for_setup(until)? else {
                return missing_publication(
                    registry,
                    binding,
                    &logical,
                    PublicationState::Empty,
                    true,
                );
            };
            selected
        } else {
            collection.select_existing_locked()?
        };
        let store = &selected.store;
        let database = store.directory().join(crate::index::DATABASE_FILE);
        let has_database = if verify_current {
            std::fs::symlink_metadata(&database)
                .with_context(|| format!("unverified publication {}", database.display()))?;
            true
        } else {
            database.try_exists()?
        };
        if has_database {
            ensure!(
                !store.directory().join("current.sqlite3").try_exists()?,
                "mixed checkpoint publication formats"
            );
            store.ensure_index_ready()?;
            crate::managed_collection::reject_file_aliases(
                &database,
                &std::fs::symlink_metadata(&database)?,
            )?;
        }
        if has_database && crate::index::is_legacy_database(&database)? {
            let revision = crate::sqlite::persistent_revision(store.directory())?
                .ok_or_else(|| anyhow::anyhow!("legacy checkpoint publication missing"))?;
            ensure!(
                revision.root == registration.root
                    && revision.collection == registration.collection,
                "foreign legacy checkpoint publication"
            );
            PublicationState::Legacy { revision }
        } else if let Some(head) =
            store.checkpoint_current_head(&registration.root, &registration.collection)?
        {
            let token = head.token()?;
            PublicationState::Current { head, token }
        } else {
            PublicationState::Empty
        }
    };
    if verify_current && matches!(publication, PublicationState::Legacy { .. }) {
        return Err(anyhow::Error::new(crate::index::IncompatibleIndex)
            .context("storage uses an obsolete publication format"));
    }
    Ok(publication)
}

fn capture_jobs(registry: &ServiceRegistry, snapshot: &mut CheckpointSnapshot) -> Result<()> {
    let mut statement = registry
        .connection
        .prepare("SELECT id FROM service_jobs ORDER BY seq")?;
    let ids = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(ids.len() <= 1024, CheckpointLimit("job count"));
    for id in ids {
        let record = registry.job(id.parse()?)?;
        let mut job = JobCheckpoint {
            record,
            configuration_digest: None,
            original_engine: None,
            configuration_kind: None,
        };
        use rusqlite::OptionalExtension;
        let payload: Option<Vec<u8>> = registry
            .connection
            .query_row(
                "SELECT substr(payload,1,16641) FROM service_configuration WHERE job=?1",
                [&id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(payload) = payload {
            ensure!(
                payload.len() <= 16640,
                CheckpointLimit("configuration bytes")
            );
            let work: airk_core::service_configuration::ConfigurationWork =
                serde_json::from_slice(&payload)?;
            work.request.validate()?;
            job.original_engine = Some(work.engine);
            job.configuration_kind =
                serde_json::to_value(&work.request.configuration)?["operation"]
                    .as_str()
                    .map(str::to_owned);
            job.configuration_digest = Some(framed_digest(
                b"airk/checkpoint-configuration/1",
                &[&payload],
            ));
        }
        if matches!(job.record.state, JobState::Pending | JobState::Running) {
            snapshot.unfinished.push(UnfinishedWork {
                owner: "service_jobs".into(),
                id,
                kind: job
                    .configuration_kind
                    .clone()
                    .unwrap_or_else(|| format!("{:?}", job.record.kind)),
                state: format!("{:?}", job.record.state),
                original_engine: job.original_engine,
                payload_digest: job.configuration_digest,
            });
        }
        // Parse and validate every retained job/configuration before reducing
        // duplicate expansion. The complete table digest still covers them all.
        if snapshot.schema == 1 || matches!(job.record.state, JobState::Pending | JobState::Running)
        {
            snapshot.jobs.push(job);
        }
    }
    Ok(())
}
fn capture_requests(connection: &Connection, snapshot: &mut CheckpointSnapshot) -> Result<()> {
    let mut statement = connection.prepare("SELECT namespace,epoch,nonce,caller,job FROM service_requests ORDER BY namespace,epoch,nonce,caller")?;
    let mut rows = statement.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        count += 1;
        ensure!(count <= 4096, CheckpointLimit("request count"));
        let request = RequestCheckpoint {
            namespace: row.get::<_, String>(0)?.parse()?,
            epoch: u64::try_from(row.get::<_, i64>(1)?)?,
            nonce: row.get::<_, String>(2)?.parse()?,
            caller: row.get::<_, String>(3)?.parse()?,
            job: row.get::<_, String>(4)?.parse()?,
        };
        if snapshot.schema == 1 || snapshot.jobs.iter().any(|job| job.record.id == request.job) {
            snapshot.requests.push(request);
        }
    }
    Ok(())
}
fn capture_other_work(connection: &Connection, snapshot: &mut CheckpointSnapshot) -> Result<()> {
    capture_operation_receipts(connection, snapshot)?;
    // Unknown phases stay blocked. These are observations, never transition or
    // retry authority; the original Store owners retain every receipt/payload.
    for (owner, sql) in [
        (
            "service_plans",
            "SELECT id,'plan',phase,engine,request FROM service_plans WHERE phase NOT IN('complete','failed','canceled') ORDER BY id",
        ),
        (
            "service_lifecycle",
            "SELECT id,'lifecycle',phase,NULL,request FROM service_lifecycle WHERE phase NOT IN('complete','abandoned') ORDER BY id",
        ),
        (
            "service_background",
            "SELECT project,'source_update','pending',NULL,CAST(revision AS BLOB) FROM service_background WHERE source_pending=1 ORDER BY project",
        ),
        (
            "service_watch",
            "SELECT project,'source_reconciliation','pending',NULL,roots FROM service_watch WHERE requested>indexed ORDER BY project",
        ),
    ] {
        let mut statement = connection.prepare(sql)?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            ensure!(
                snapshot.unfinished.len() + snapshot.retained_intents.len() < 4096,
                CheckpointLimit("unfinished operation count")
            );
            let engine: Option<String> = row.get(3)?;
            let payload: Vec<u8> = row.get(4)?;
            ensure!(
                payload.len() <= MAX_ROW_BYTES,
                CheckpointLimit("operation payload")
            );
            let work = UnfinishedWork {
                owner: owner.into(),
                id: row.get(0)?,
                kind: row.get(1)?,
                state: row.get(2)?,
                original_engine: engine.map(|id| id.parse()).transpose()?,
                payload_digest: Some(framed_digest(b"airk/checkpoint-operation/1", &[&payload])),
            };
            if matches!(owner, "service_background" | "service_watch") {
                ensure!(
                    work.original_engine.is_none(),
                    "assigned work cannot become a retained desired-state intent"
                );
                snapshot.retained_intents.push(work);
            } else {
                snapshot.unfinished.push(work);
            }
        }
    }
    Ok(())
}

pub(in crate::service::registry) mod receipts;
use receipts::capture_operation_receipts;

#[cfg(test)]
mod history_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::service::{JobKind, ProjectRegistration, RequestKey};

    #[test]
    fn absent_registry_is_explicit_and_does_not_initialize_state() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let state = snapshot(directory.path())?;
        assert!(state.registry_schema.is_none());
        assert!(state.namespace.is_none());
        assert!(state.complete);
        assert_eq!(std::fs::read_dir(directory.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn live_capacity_preflight_does_not_open_unacknowledged_collection_state() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let control = directory.path().join("control");
        std::fs::create_dir(&control)?;
        let mut registry = ServiceRegistry::open(&control, Incarnation::from_bytes([7; 16]))?;
        let data = directory.path().join("data");
        let project = ProjectRegistration::new(
            directory
                .path()
                .join("missing-source")
                .to_string_lossy()
                .into_owned(),
            data.to_string_lossy().into_owned(),
            "fixture".into(),
        )?;
        registry.register(&project)?;
        // An in-progress worker has not yet installed its complete native owner.
        let logical = data.join("collections-1.4").join("fixture");
        std::fs::create_dir_all(&logical)?;
        preflight_capacity(&control)?;
        assert!(
            snapshot(&control).is_err(),
            "final capture must validate the publication owner"
        );
        assert_eq!(std::fs::read_dir(&logical)?.count(), 0);
        Ok(())
    }

    #[test]
    fn checkpoint_retry_classification_retains_native_error_identity() {
        let held = anyhow::Error::new(std::fs::TryLockError::WouldBlock)
            .context("owned collection is applying");
        assert!(is_read_contention(&held));
        let sqlite = anyhow::Error::new(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            None,
        ));
        assert!(is_read_contention(&sqlite));
        // A group whose rule needs a folder's publication waits for that folder.
        let folder = anyhow::Error::new(crate::service::collection::SelectionContention)
            .context("the roster of a group");
        assert!(is_read_contention(&folder));
        assert!(super::super::source_scope_retryable(&folder));
        assert!(!is_read_contention(&anyhow::anyhow!("busy current writer")));
        assert!(!is_read_contention(&anyhow::Error::new(CheckpointLimit(
            "observation deadline"
        ))));
        assert!(!is_read_contention(
            &std::io::Error::new(std::io::ErrorKind::PermissionDenied, "busy").into()
        ));
    }

    #[test]
    fn checkpoint_current_observer_never_creates_missing_gate_metadata() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let logical = directory.path().join("collections-1.4").join("fixture");
        let slot = logical
            .join("incarnations")
            .join(Incarnation::from_bytes([9; 16]).to_string());
        std::fs::create_dir_all(&slot)?;
        let store = crate::FileStore::new(&slot);
        assert!(
            store
                .checkpoint_current_head("/missing-source-is-not-opened", "fixture")
                .is_err()
        );
        assert_eq!(std::fs::read_dir(&slot)?.count(), 0);
        assert!(!logical.join(".current-gates").exists());
        assert!(
            !directory
                .path()
                .join("service-data-1.4.lifecycle.lock")
                .exists()
        );
        Ok(())
    }

    #[test]
    fn stable_complete_snapshot_retains_original_request_and_refuses_unadapted_engine_change()
    -> Result<()> {
        let directory = tempfile::tempdir()?;
        let namespace = Incarnation::from_bytes([3; 16]);
        let control = directory.path().join("control");
        std::fs::create_dir(&control)?;
        let mut registry = ServiceRegistry::open(&control, namespace)?;
        let project = ProjectRegistration::new(
            directory
                .path()
                .join("missing-source")
                .to_string_lossy()
                .into_owned(),
            directory
                .path()
                .join("missing-storage")
                .to_string_lossy()
                .into_owned(),
            "checkpoint-fixture".into(),
        )?;
        registry.register(&project)?;
        let (_, epoch) = registry.request_epoch()?;
        let caller = Incarnation::from_bytes([4; 16]);
        let key = RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([5; 16]),
        };
        let job = registry.enqueue(project.binding, caller, &key, JobKind::Index)?;
        let before = registry.connection.total_changes();
        let first = snapshot(&control)?;
        let second = snapshot(&control)?;
        assert_eq!(first.digest()?, second.digest()?);
        assert_eq!(registry.connection.total_changes(), before);
        assert_eq!(first.project_bindings, vec![project.binding]);
        assert!(first.jobs.iter().any(|saved| saved.record.id == job.id));
        assert!(
            first
                .requests
                .iter()
                .any(|saved| saved.namespace == namespace
                    && saved.epoch == epoch
                    && saved.nonce == key.nonce
                    && saved.caller == caller
                    && saved.job == job.id)
        );
        assert_eq!(
            first
                .tables
                .iter()
                .find(|table| table.name == "service_jobs")
                .unwrap()
                .rows,
            Some(first.jobs.len())
        );
        let old = Sha256Digest::from_bytes([1; 32]);
        let new = Sha256Digest::from_bytes([2; 32]);
        first.require_compatible(Some(old), old)?;
        assert!(first.require_compatible(Some(old), new).is_err());
        assert!(first.require_compatible(None, new).is_err());
        assert_eq!(registry.job(job.id)?.state, JobState::Pending);
        registry.connection.execute("INSERT INTO service_events(observed_ms,project,kind) VALUES(1,?1,'checkpoint_fixture')", [project.binding.to_string()])?;
        assert_eq!(
            first.digest()?,
            snapshot(&control)?.digest()?,
            "cached telemetry and allocator state are not restart-restorable work"
        );
        registry.cancel_pending(job.id)?;
        assert_ne!(
            first.digest()?,
            snapshot(&control)?.digest()?,
            "accepted request outcome is durable checkpoint state"
        );
        registry.configure_watch(project.binding, true)?;
        super::super::background::set(&registry.connection, project.binding, true)?;
        let retained = snapshot(&control)?;
        assert!(retained.unfinished.is_empty());
        for kind in ["source_update", "source_reconciliation"] {
            assert!(
                retained
                    .retained_intents
                    .iter()
                    .any(|intent| intent.kind == kind && intent.original_engine.is_none()),
                "{kind}"
            );
        }
        retained.require_compatible(Some(old), new)?;
        assert_eq!(registry.job(job.id)?.state, JobState::Canceled);
        assert!(retained.requests.is_empty());
        let legacy = snapshot_for_schema(&control, 1)?;
        assert!(
            legacy
                .requests
                .iter()
                .any(|saved| saved.job == job.id && saved.nonce == key.nonce)
        );
        assert_eq!(legacy.jobs.len(), 1);
        assert_eq!(legacy.tables, retained.tables);
        legacy.require_compatible(Some(old), new)?;
        let mut unsupported = retained.clone();
        unsupported.retained_intent_contract = 2;
        assert!(unsupported.require_compatible(Some(old), new).is_err());
        let mut falsely_assigned = retained;
        falsely_assigned.retained_intents[0].original_engine = Some(old);
        assert!(falsely_assigned.require_compatible(Some(old), new).is_err());
        Ok(())
    }

    #[test]
    fn complete_roster_never_silently_omits_an_oversized_native_row() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let registry = ServiceRegistry::open(directory.path(), Incarnation::from_bytes([6; 16]))?;
        // The layout bounds this column, so only a damaged file can hold it.
        registry.connection.execute_batch("PRAGMA ignore_check_constraints=ON; INSERT INTO service_private_paths VALUES(CAST(zeroblob(65537) AS TEXT));")?;
        let error = snapshot(directory.path()).unwrap_err();
        assert!(
            error.downcast_ref::<CheckpointLimit>().is_some(),
            "{error:#}"
        );
        assert_eq!(
            registry.connection.query_row(
                "SELECT length(CAST(path AS BLOB)) FROM service_private_paths",
                [],
                |row| row.get::<_, i64>(0)
            )?,
            65537
        );
        Ok(())
    }

    #[test]
    fn corrupt_index_classifier_excludes_locks_permissions_and_incompatible_versions() {
        use crate::index::{CorruptIndex, IncompatibleIndex, is_corrupt_index_error};

        // Never corrupt: raw errors from non-index sources (registry, receipt, pointer,
        // locks, permissions, SQLITE_SCHEMA, QueryReturnedNoRows, raw serde_json::Error,
        // IncompatibleIndex, symlinks).
        let perm = anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "permission denied",
        ));
        assert!(!is_corrupt_index_error(&perm));
        let would_block = anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "locked",
        ));
        assert!(!is_corrupt_index_error(&would_block));
        let busy = anyhow::Error::new(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error {
                code: rusqlite::ErrorCode::DatabaseBusy,
                extended_code: 5,
            },
            Some("database is locked".into()),
        ));
        assert!(!is_corrupt_index_error(&busy));
        let cannot_open = anyhow::Error::new(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error {
                code: rusqlite::ErrorCode::CannotOpen,
                extended_code: 14,
            },
            Some("unable to open database file".into()),
        ));
        assert!(!is_corrupt_index_error(&cannot_open));
        let incompatible = anyhow::Error::new(IncompatibleIndex);
        assert!(!is_corrupt_index_error(&incompatible));
        let symlink = anyhow::anyhow!("symlink alias rejected on database");
        assert!(!is_corrupt_index_error(&symlink));
        let schema_changed =
            crate::index::classify_index_sqlite_error(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error {
                    code: rusqlite::ErrorCode::SchemaChanged,
                    extended_code: 17,
                },
                Some("database schema has changed".into()),
            ));
        assert!(
            !is_corrupt_index_error(&schema_changed),
            "SQLITE_SCHEMA can occur from another connection on a healthy index"
        );
        let no_rows =
            crate::index::classify_index_sqlite_error(rusqlite::Error::QueryReturnedNoRows);
        assert!(!is_corrupt_index_error(&no_rows));
        let raw_json: anyhow::Error = serde_json::from_slice::<serde_json::Value>(b"{bad")
            .unwrap_err()
            .into();
        assert!(
            !is_corrupt_index_error(&raw_json),
            "untyped serde_json::Error from a non-index file must never count as index damage"
        );
        let raw_sqlite = anyhow::Error::new(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error {
                code: rusqlite::ErrorCode::NotADatabase,
                extended_code: 26,
            },
            Some("file is not a database".into()),
        ));
        assert!(
            !is_corrupt_index_error(&raw_sqlite),
            "untyped rusqlite::Error from a non-index database (e.g. service registry) must never count as index damage"
        );

        // Typed index-file damage: CorruptIndex and index-file SQLite corruption.
        let direct = anyhow::Error::new(CorruptIndex("truncated active.json".into()));
        assert!(is_corrupt_index_error(&direct));
        let not_db = crate::index::classify_index_sqlite_error(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error {
                code: rusqlite::ErrorCode::NotADatabase,
                extended_code: 26,
            },
            Some("file is not a database".into()),
        ));
        assert!(is_corrupt_index_error(&not_db));
        let corrupt = crate::index::classify_index_sqlite_error(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error {
                code: rusqlite::ErrorCode::DatabaseCorrupt,
                extended_code: 11,
            },
            Some("database disk image is malformed".into()),
        ));
        assert!(is_corrupt_index_error(&corrupt));
    }
}

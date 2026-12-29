// SPDX-License-Identifier: Apache-2.0
//! Normal reviewed index setup, distinct from upgrade imports. Native adapters
//! validate filesystem identity; this adapter owns bounded metadata and receipts.
use super::ServiceRegistry;
use crate::service::collection::Collection;
pub use airk_core::catalog_setup::{
    IndexSetupReceipt, IndexSetupRequest, PreparationEvidence, SetupCompletion,
    SetupPolicyAdmission, SetupPreparationReview, SetupSource, SetupStage,
};
use airk_core::{
    catalog_management::{MAX_RECEIPT_BYTES, catalog_operation_id},
    catalog_setup::{
        MovedGeneratedFiles, SetupExclusion, SetupMove, canonical_setup_exclusions,
        canonical_setup_sources, setup_index_id, setup_source_ids, validate_setup_sources,
    },
    generated_files::GeneratedFilesDefault,
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{CatalogRevision, IndexId, SourceImportState, SourceRootId, encoded_size},
    service::{ProjectBinding, ProjectRegistration, RequestKey},
    service_configuration::ConfigurationWork,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const KIND: &str = "catalog_index_setup";

mod saved;
pub use saved::Reviewed;
pub(super) use saved::SavedSetup;

/// The reservation found no saved request and stopped before attempting commit.
#[derive(Debug)]
pub struct IndexSetupReservationRejected(String);

impl std::fmt::Display for IndexSetupReservationRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexSetupConflict {
    StaleRevision,
    ExistingIndex,
    ExistingRegistration,
    OccupiedStorage,
    RetainedStorage,
    MoveBusy,
}

impl std::fmt::Display for IndexSetupConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::StaleRevision => "index setup review is stale",
            Self::ExistingIndex => {
                "index setup already has a library identity; review the existing index"
            }
            Self::ExistingRegistration => {
                "existing native registration requires reviewed metadata completion"
            }
            Self::OccupiedStorage => {
                "custom index storage is occupied without matching native ownership"
            }
            Self::RetainedStorage => {
                "this storage still holds the index of a removed folder; purge that index first"
            }
            Self::MoveBusy => {
                "the index cannot move while its sources or exclusions change, or before the index files of its last move are deleted"
            }
        })
    }
}

impl std::error::Error for IndexSetupConflict {}

mod checkpoint;
#[cfg(test)]
mod legacy_adoption;
mod metadata;
pub(crate) use checkpoint::uninitialized_legacy_adoption;

/// Read-only native encoding preflight. Its digest binds actual defaults and
/// individual native format budgets; syntax alone is not filesystem authority.
pub fn validate_setup_metadata_plan(
    control: &Path,
    request: &IndexSetupRequest,
) -> Result<Sha256Digest> {
    metadata::Metadata::from_request(control, request)?.digest(request)
}

pub(crate) fn native_setup_scratch_name(name: &str, bytes: &[u8]) -> String {
    let digest = framed_digest(b"airk/catalog-setup-file/1", &[name.as_bytes(), bytes]);
    format!(".setup-write-{}", &digest.to_string()[..32])
}

#[cfg(any(unix, windows))]
#[path = "service_catalog_setup_storage.rs"]
pub mod storage;

/// This is deliberately not deserializable. Only the native setup owner may
/// construct it after validating reserved storage ownership and the exact saved
/// source configuration. Construction checks metadata syntax, not filesystem
/// truth; a frontend assertion or a digest alone is never preparation proof.
pub struct NativeIndexPreparation {
    registration: ProjectRegistration,
    sources: Vec<SetupSource>,
    storage_identity: Sha256Digest,
    source_configuration_digest: Sha256Digest,
    review: SetupPreparationReview,
    legacy_adoption: Option<Sha256Digest>,
}
impl NativeIndexPreparation {
    pub fn from_validated_native_review(
        registration: ProjectRegistration,
        sources: Vec<SetupSource>,
        storage_identity: Sha256Digest,
        source_configuration_digest: Sha256Digest,
        review: SetupPreparationReview,
    ) -> Result<Self> {
        registration.validate()?;
        validate_setup_sources(&registration, &sources)?;
        encoded_size(&(registration.clone(), sources.clone()), MAX_RECEIPT_BYTES)?;
        Ok(Self {
            registration,
            sources,
            storage_identity,
            source_configuration_digest,
            review,
            legacy_adoption: None,
        })
    }
    fn evidence(&self, request: &IndexSetupRequest) -> Result<PreparationEvidence> {
        ensure!(
            self.registration == request.registration
                && canonical_setup_sources(&self.sources)?
                    == canonical_setup_sources(&request.sources)?,
            "native preparation differs from reserved sources or storage"
        );
        let digest = framed_digest(
            b"airk/catalog-index-setup-prepared/1",
            &[&serde_json::to_vec(&(
                request.identity()?,
                &self.registration,
                canonical_setup_sources(&self.sources)?,
                self.storage_identity,
                self.source_configuration_digest,
                &self.review,
            ))?],
        );
        let digest = match self.legacy_adoption {
            None => digest,
            Some(plan) => framed_digest(
                b"airk/catalog-legacy-adoption-prepared/1",
                &[digest.as_bytes(), plan.as_bytes()],
            ),
        };
        Ok(PreparationEvidence {
            digest,
            storage_identity: self.storage_identity,
            source_configuration_digest: self.source_configuration_digest,
            review: self.review.clone(),
            legacy_adoption: self.legacy_adoption,
        })
    }
}

fn number(revision: CatalogRevision) -> i64 {
    i64::try_from(revision.get()).expect("validated catalog revision")
}
fn catalog(db: &Connection) -> Result<super::CatalogState> {
    super::validate_existing(db)?;
    let state = super::state(db)?;
    ensure!(
        state.activated,
        "index setup requires qualified catalog activation"
    );
    Ok(state)
}
fn no_pending_fence(db: &Connection) -> Result<()> {
    let pending: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM index_operation_receipts WHERE kind='catalog_management_fenced' AND stage<>'metadata_applied')", [], |row| row.get(0))?;
    ensure!(
        !pending,
        "index setup blocked by pending native authority fence"
    );
    super::super::lifecycle::require_catalog_admission(db)
}
fn current_key(db: &Connection, key: &RequestKey) -> Result<()> {
    let (namespace, epoch): (String, i64) = db.query_row(
        "SELECT incarnation,request_epoch FROM service_meta WHERE id=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    ensure!(
        key.namespace.to_string() == namespace && u64::try_from(epoch)? == key.epoch,
        "index setup request key expired"
    );
    Ok(())
}
fn saved(db: &Connection, caller: Incarnation, key: &RequestKey) -> Result<Option<SavedSetup>> {
    let row: Option<(String,String,i64,Vec<u8>)> = db.query_row("SELECT kind,stage,revision,substr(payload,1,?2) FROM index_operation_receipts WHERE id=?1", params![catalog_operation_id(caller,key)?.to_string(),saved::READ_BYTES], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).optional()?;
    let Some((kind, stage, revision, bytes)) = row else {
        return Ok(None);
    };
    ensure!(
        kind == KIND,
        "index setup request key belongs to another operation"
    );
    let saved = SavedSetup::decode(&bytes)?;
    let receipt = &saved.receipt;
    ensure!(
        receipt.request.caller == caller
            && receipt.request.key == *key
            && stage == receipt.stage.as_str()
            && revision == number(receipt.catalog_revision),
        "index setup receipt owner or stage conflict"
    );
    Ok(Some(saved))
}
/// The completed setup behind this operation. None when another kind of
/// operation, or none, has this ID.
pub(super) fn completed(
    db: &Connection,
    operation: Incarnation,
) -> Result<Option<IndexSetupReceipt>> {
    let bytes: Option<Vec<u8>> = db.query_row("SELECT substr(payload,1,16385) FROM index_operation_receipts WHERE id=?1 AND kind=?2 AND stage='ready'", params![operation.to_string(), KIND], |row| row.get(0)).optional()?;
    bytes
        .map(|bytes| {
            ensure!(
                bytes.len() <= MAX_RECEIPT_BYTES,
                "index setup receipt exceeds bound"
            );
            let receipt: IndexSetupReceipt = serde_json::from_slice(&bytes)?;
            receipt.validate()?;
            ensure!(
                receipt.operation_id == operation && receipt.stage == SetupStage::Ready,
                "index setup receipt identity changed"
            );
            Ok(receipt)
        })
        .transpose()
}
fn replace(db: &Connection, before: &SavedSetup, after: &SavedSetup) -> Result<()> {
    let (old, new) = (&before.receipt, &after.receipt);
    ensure!(db.execute("UPDATE index_operation_receipts SET stage=?1,revision=?2,payload=?3 WHERE id=?4 AND kind=?5 AND stage=?6 AND payload=?7", params![new.stage.as_str(),number(new.catalog_revision),after.encode()?,new.operation_id.to_string(),KIND,old.stage.as_str(),before.encode()?])? == 1, "index setup receipt changed");
    Ok(())
}
/// The index files of a removed folder keep their storage until they are gone.
fn no_retained_index(db: &Connection, request: &IndexSetupRequest) -> Result<()> {
    let retained: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM index_definitions i JOIN projects p ON p.binding=i.legacy_binding WHERE i.data_root=?1 AND i.collection=?2 AND i.tombstone=1 AND p.registered=0 AND p.cleanup_guard IS NOT NULL)",
        params![
            request.registration.data_root,
            request.registration.collection
        ],
        |row| row.get(0),
    )?;
    ensure!(!retained, IndexSetupConflict::RetainedStorage);
    Ok(())
}
/// One folder with one storage place and collection is one index. A move keeps
/// its index and has its own check.
fn no_saved_binding(db: &Connection, request: &IndexSetupRequest) -> Result<()> {
    let binding = request.registration.binding.to_string();
    let occupied: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM index_definitions WHERE legacy_binding=?1 OR id=?2)",
        params![binding, setup_index_id(request)?.to_string()],
        |row| row.get(0),
    )?;
    ensure!(!occupied, IndexSetupConflict::ExistingIndex);
    let existing: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE binding=?1)",
        [binding],
        |row| row.get(0),
    )?;
    ensure!(!existing, IndexSetupConflict::ExistingRegistration);
    Ok(())
}
/// An index and the parts of it that a move takes along.
pub struct MovedIndex {
    pub name: String,
    pub registration: ProjectRegistration,
    pub sources: Vec<SetupSource>,
    /// In the order of `sources`.
    pub source_ids: Vec<SourceRootId>,
    pub exclusions: Vec<SetupExclusion>,
    /// Read from its policy and its present storage.
    pub generated_files: Option<MovedGeneratedFiles>,
    pub watch: bool,
    pub paused: bool,
    pub definition_revision: CatalogRevision,
    pub source_revision: CatalogRevision,
}

/// The default for generated files in the present storage of an index. An index
/// whose storage is gone or damaged beyond use has none, so its files are not
/// left out in another place without the user.
fn stored_default(registration: &ProjectRegistration) -> Result<Option<GeneratedFilesDefault>> {
    let data = Path::new(&registration.data_root);
    let collection = data.join("collections-1.4").join(&registration.collection);
    if !collection.try_exists()? {
        return Ok(None);
    }
    let selected = Collection::existing(data, &registration.root, &registration.collection)?;
    match selected.select() {
        Ok(selected) => crate::generated_files::load(selected.store.directory()),
        Err(error) if error.is::<crate::index::CorruptIndex>() => Ok(None),
        Err(error) => Err(error),
    }
}

/// The index of a move as it is now. A folder that is gone, or that is not
/// ready, cannot move.
fn movable(db: &Connection, id: IndexId) -> Result<MovedIndex> {
    let known: Option<bool> = db
        .query_row(
            "SELECT tombstone FROM index_definitions WHERE id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    ensure!(known == Some(false), IndexSetupConflict::StaleRevision);
    let index = super::operations::index_record(db, id)?;
    ensure!(
        index.source_import == SourceImportState::Complete,
        IndexSetupConflict::MoveBusy
    );
    // One move at a time: the files of the last one wait for the first complete
    // build in the present storage and are then deleted.
    ensure!(
        !super::super::project_removal::left_storage(db, id)?,
        IndexSetupConflict::MoveBusy
    );
    let policy = super::policy::snapshot(db, id)?;
    ensure!(
        policy
            .as_ref()
            .is_none_or(|policy| policy.application.is_some()),
        IndexSetupConflict::MoveBusy
    );
    let binding = index.backing.binding.to_string();
    let row: Option<(Vec<u8>, bool)> = db
        .query_row(
            "SELECT substr(payload,1,20481),paused FROM projects WHERE binding=?1 AND registered=1 AND cleanup_guard IS NULL",
            [&binding],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (payload, paused) = row.context(IndexSetupConflict::StaleRevision)?;
    let watch: Option<bool> = db
        .query_row(
            "SELECT enabled FROM service_watch WHERE project=?1",
            [&binding],
            |row| row.get(0),
        )
        .optional()?;
    let roots = super::policy::source_roots(db, id)?;
    let mut exclusions = Vec::new();
    if let Some(policy) = &policy {
        ensure!(
            policy.policy.positive_includes.is_none(),
            "a policy with positive includes cannot move"
        );
        for rule in &policy.policy.denies {
            let source = roots
                .iter()
                .find(|root| root.id == rule.source_root_id)
                .context("exclusion names an unknown source")?;
            exclusions.push(SetupExclusion {
                source: source.canonical_path.clone(),
                kind: rule.kind,
                path: rule.path.clone(),
                size: rule.size,
            });
        }
    }
    let source_ids = roots.iter().map(|root| root.id).collect();
    let registration = super::super::decode(&payload, 0, paused)?.registration;
    let generated_files = MovedGeneratedFiles::of(
        stored_default(&registration)?,
        policy.and_then(|policy| policy.policy.generated_files),
    );
    Ok(MovedIndex {
        name: index.name,
        registration,
        sources: roots
            .into_iter()
            .map(|root| SetupSource {
                canonical_path: root.canonical_path,
                aliases: root.aliases,
                owner: root.owner,
            })
            .collect(),
        source_ids,
        exclusions: canonical_setup_exclusions(exclusions),
        generated_files,
        watch: watch.unwrap_or(false),
        paused,
        definition_revision: index.definition_revision,
        source_revision: index.source_revision,
    })
}

/// Refuses a move whose index has changed since the review, or whose new
/// storage is not free. Every step of the move repeats this check, because the
/// index stays in use until the last one.
fn check_move(
    db: &Connection,
    request: &IndexSetupRequest,
    moves: SetupMove,
) -> Result<MovedIndex> {
    let index = movable(db, moves.index_id)?;
    ensure!(
        index.registration.binding == moves.from
            && index.registration.root == request.registration.root
            && index.registration.collection == request.registration.collection
            && index.definition_revision == moves.definition_revision
            && index.source_revision == moves.source_revision
            && index.name == request.name
            && index.sources == request.sources
            && index.exclusions == request.exclusions
            && index.watch == request.setup_watch,
        IndexSetupConflict::StaleRevision
    );
    let binding = request.registration.binding.to_string();
    let occupied: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM index_definitions WHERE legacy_binding=?1 OR (data_root=?2 AND collection=?3))",
        params![binding, request.registration.data_root, request.registration.collection],
        |row| row.get(0),
    )?;
    ensure!(!occupied, IndexSetupConflict::OccupiedStorage);
    let leaving: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE binding=?1)",
        [binding],
        |row| row.get(0),
    )?;
    ensure!(!leaving, IndexSetupConflict::MoveBusy);
    Ok(index)
}

fn additional(request: &IndexSetupRequest) -> Vec<String> {
    request
        .sources
        .iter()
        .filter(|source| !source.owner)
        .map(|source| source.canonical_path.clone())
        .collect()
}

/// Legacy registration/setup cannot activate an index whose normal reservation
/// has not completed native preparation. This guard is metadata-only.
pub(in crate::service::registry) fn require_registration_admission(
    db: &Connection,
    registration: &ProjectRegistration,
    admission: super::super::RegistrationAdmission<'_>,
) -> Result<()> {
    if let super::super::RegistrationAdmission::Reserved(receipt) = admission {
        let state = catalog(db)?;
        let stored = saved(db, receipt.request.caller, &receipt.request.key)?;
        // A new folder registers with its reservation. A move registers its new
        // storage only once it is prepared.
        ensure!(
            stored.is_some_and(|stored| stored.receipt == *receipt)
                && receipt.request.registration == *registration
                && state.namespace == receipt.request.key.namespace
                && if receipt.request.moves.is_some() {
                    receipt.stage == SetupStage::Prepared
                } else {
                    receipt.stage == SetupStage::Reserved
                        && state.revision == receipt.request.expected_catalog_revision
                },
            "registration lacks its exact native setup reservation"
        );
        no_pending_fence(db)?;
        return Ok(());
    }
    if super::admitted(db)? {
        no_pending_fence(db)?;
        let exact:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM index_definitions i JOIN projects p ON p.binding=i.active_registration WHERE i.legacy_binding=?1 AND i.active_registration=?1 AND i.backing_root=?2 AND i.data_root=?3 AND i.collection=?4 AND i.tombstone=0 AND i.source_import_state='complete' AND p.registered=1 AND p.cleanup_guard IS NULL)",params![registration.binding.to_string(),registration.root,registration.data_root,registration.collection],|row|row.get(0))?;
        ensure!(
            exact,
            "live catalog registration requires its ready canonical index mapping"
        );
        let collision: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM index_definitions WHERE data_root=?1 AND collection=?2 AND legacy_binding<>?3)", params![registration.data_root, registration.collection, registration.binding.to_string()], |row| row.get(0))?;
        ensure!(
            !collision,
            "index backing storage belongs to another source binding"
        );
    }
    Ok(())
}

/// Points an index at its prepared storage. Its ID, sources, groups, sharing and
/// default uses stay. The caller admits its exclusions, queues its first build
/// and releases the storage that it leaves, in the same transaction.
fn switch_storage(
    db: &Connection,
    root: &Path,
    before: &IndexSetupReceipt,
    after: &IndexSetupReceipt,
) -> Result<()> {
    let registration = &before.request.registration;
    let moves = before.request.moves.context("not a move")?;
    super::super::register_project_in(
        db,
        root,
        registration,
        None,
        false,
        super::super::RegistrationAdmission::Reserved(before),
    )?;
    db.execute(
        "DELETE FROM index_source_policies WHERE index_id=?1",
        [after.index_id.to_string()],
    )?;
    ensure!(
        db.execute(
            "UPDATE index_definitions SET legacy_binding=?1,active_registration=?1,data_root=?2,definition_revision=?3,source_revision=?4,policy_epoch=0,policy_digest=NULL WHERE id=?5 AND legacy_binding=?6 AND source_revision=?7 AND tombstone=0 AND source_import_state='complete'",
            params![
                registration.binding.to_string(),
                registration.data_root,
                number(moves.definition_revision.next()?),
                number(after.source_revision),
                after.index_id.to_string(),
                moves.from.to_string(),
                number(before.source_revision),
            ],
        )? == 1,
        "moved index changed"
    );
    let registered: Vec<u8> = db.query_row(
        "SELECT substr(payload,1,20481) FROM projects WHERE binding=?1 AND registered=1",
        [registration.binding.to_string()],
        |row| row.get(0),
    )?;
    ensure!(
        super::super::decode(&registered, 0, false)?.registration == *registration
            && super::operations::index_record(db, after.index_id)?.backing == *registration,
        "the moved index and its registration name different storage"
    );
    // A paused folder stays paused.
    db.execute(
        "UPDATE projects SET paused=(SELECT paused FROM projects WHERE binding=?1) WHERE binding=?2",
        params![moves.from.to_string(), registration.binding.to_string()],
    )?;
    Ok(())
}

pub(super) fn reserved_sources(db: &Connection, receipt: &IndexSetupReceipt) -> Result<()> {
    let request = &receipt.request;
    if let Some(moves) = request.moves {
        let index = check_move(db, request, moves)?;
        ensure!(
            index.source_ids == receipt.source_ids,
            "moved index sources changed"
        );
        ensure!(
            index.generated_files == receipt.generated_files,
            IndexSetupConflict::StaleRevision
        );
        return Ok(());
    }
    let (payload, registered, cleanup): (Vec<u8>, bool, Option<String>) = db.query_row(
        "SELECT substr(payload,1,20481),registered,cleanup_guard FROM projects WHERE binding=?1",
        [request.registration.binding.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    ensure!(
        payload == serde_json::to_vec(&request.registration)? && registered && cleanup.is_none(),
        "reserved registration changed or was removed"
    );
    let (binding, active, source, import, tombstone): (String,Option<String>,i64,String,bool) = db.query_row("SELECT legacy_binding,active_registration,source_revision,source_import_state,tombstone FROM index_definitions WHERE id=?1", [receipt.index_id.to_string()], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?)))?;
    ensure!(
        binding == request.registration.binding.to_string()
            && active.as_deref() == Some(binding.as_str())
            && source == number(CatalogRevision::INITIAL)
            && import == "pending_metadata"
            && !tombstone,
        "reserved index source metadata changed"
    );
    let count: i64 = db.query_row(
        "SELECT count(*) FROM index_sources WHERE index_id=?1",
        [receipt.index_id.to_string()],
        |row| row.get(0),
    )?;
    ensure!(
        usize::try_from(count)? == request.sources.len(),
        "reserved source set changed"
    );
    for (source, id) in request.sources.iter().zip(&receipt.source_ids) {
        let row: (String, bool, bool) = db.query_row(
            "SELECT canonical_path,owner,enabled FROM index_sources WHERE index_id=?1 AND id=?2",
            params![receipt.index_id.to_string(), id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        ensure!(
            row == (source.canonical_path.clone(), source.owner, false),
            "reserved source identity or state changed"
        );
        let mut statement = db.prepare("SELECT alias FROM index_source_aliases WHERE index_id=?1 AND source_id=?2 ORDER BY alias LIMIT 17")?;
        let aliases = statement
            .query_map(
                params![receipt.index_id.to_string(), id.to_string()],
                |row| row.get::<_, String>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut expected = source.aliases.clone();
        expected.sort();
        ensure!(aliases == expected, "reserved source aliases changed");
    }
    Ok(())
}

impl ServiceRegistry {
    pub fn index_setup_receipt(
        &self,
        caller: Incarnation,
        key: &RequestKey,
    ) -> Result<Option<IndexSetupReceipt>> {
        let state = catalog(&self.connection)?;
        ensure!(
            state.namespace == key.namespace,
            "index setup namespace changed"
        );
        let saved = saved(&self.connection, caller, key)?;
        if saved.is_none() {
            current_key(&self.connection, key)?;
        }
        Ok(saved.map(|saved| saved.receipt))
    }

    /// Whether this unfinished setup saved which folders its review excluded.
    pub fn index_setup_reviewed(&self, caller: Incarnation, key: &RequestKey) -> Result<bool> {
        Ok(saved(&self.connection, caller, key)?.is_some_and(|saved| saved.reviewed.is_some()))
    }

    pub fn index_setup_pending(&self, binding: ProjectBinding) -> Result<bool> {
        catalog(&self.connection)?;
        self.connection.query_row("SELECT EXISTS(SELECT 1 FROM index_definitions WHERE legacy_binding=?1 AND source_import_state='pending_metadata')", [binding.to_string()], |row|row.get(0)).map_err(Into::into)
    }

    /// The index that a move starts from, and what it takes along.
    pub fn movable_index(&self, id: IndexId) -> Result<MovedIndex> {
        catalog(&self.connection)?;
        movable(&self.connection, id)
    }

    /// Early review of a move. The reservation repeats this under its write lock.
    pub fn preflight_index_move(&self, request: &IndexSetupRequest) -> Result<()> {
        let moves = request.moves.context("not a move")?;
        check_move(&self.connection, request, moves).map(drop)
    }

    /// Early display-name review. The reservation repeats this under its write lock.
    pub fn preflight_index_setup_name(&self, request: &IndexSetupRequest) -> Result<()> {
        super::require_index_name_available(
            &self.connection,
            &request.name,
            None,
            Some(request.registration.binding),
        )
    }

    /// Early storage review. The reservation repeats this under its write lock.
    pub fn preflight_index_setup_storage(&self, request: &IndexSetupRequest) -> Result<()> {
        no_retained_index(&self.connection, request)?;
        if request.moves.is_none() {
            no_saved_binding(&self.connection, request)?;
        }
        Ok(())
    }

    /// Reserve both the legacy storage binding and its new library identity in
    /// one transaction. No watcher, model, indexing job, Project or grant starts.
    /// What the review saw at the excluded paths is saved with it, see
    /// [`Self::see_new_folders`].
    pub fn reserve_index_setup(
        &mut self,
        request: &IndexSetupRequest,
    ) -> Result<IndexSetupReceipt> {
        self.reserve_setup_inner(request, None)
    }
    fn reserve_setup_inner(
        &mut self,
        request: &IndexSetupRequest,
        legacy_adoption: Option<Sha256Digest>,
    ) -> Result<IndexSetupReceipt> {
        request.validate()?;
        let reviewed = std::mem::take(&mut self.new_folders);
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "reserve_setup_inner",
        )?;
        let state = catalog(&tx)?;
        ensure!(
            state.namespace == request.key.namespace,
            "index setup namespace changed"
        );
        if let Some(SavedSetup {
            receipt: previous, ..
        }) = saved(&tx, request.caller, &request.key)?
        {
            ensure!(
                previous.request_digest == request.identity()?
                    && previous.legacy_adoption == legacy_adoption,
                "index setup request key conflict"
            );
            return Ok(previous);
        }
        current_key(&tx, &request.key)?;
        let receipt = Self::reserve_new_setup(
            &tx,
            &self.root,
            request,
            (!reviewed.is_empty()).then_some(reviewed),
            legacy_adoption,
            state,
        )
        .map_err(|error| {
            let message = error.to_string();
            error.context(IndexSetupReservationRejected(message))
        })?;
        tx.commit()?;
        Ok(receipt)
    }

    fn reserve_new_setup(
        tx: &rusqlite::Transaction<'_>,
        root: &Path,
        request: &IndexSetupRequest,
        reviewed: Option<Reviewed>,
        legacy_adoption: Option<Sha256Digest>,
        state: super::CatalogState,
    ) -> Result<IndexSetupReceipt> {
        no_pending_fence(tx)?;
        if request.moves.is_none() {
            super::require_index_name_available(
                tx,
                &request.name,
                None,
                Some(request.registration.binding),
            )?;
        }
        ensure!(
            state.revision == request.expected_catalog_revision,
            IndexSetupConflict::StaleRevision
        );
        no_retained_index(tx, request)?;
        let (source_ids, generated_files) = if let Some(moves) = request.moves {
            let index = check_move(tx, request, moves)?;
            (index.source_ids, index.generated_files)
        } else {
            no_saved_binding(tx, request)?;
            (setup_source_ids(request)?, None)
        };
        let source_revision = request.starting_source_revision();
        super::super::super::data_scope::check(
            Path::new(&request.registration.data_root),
            root,
            state.namespace,
        )?;
        super::super::source_isolation::validate(
            tx,
            root,
            &request.registration,
            &additional(request),
        )?;
        let receipt = IndexSetupReceipt {
            schema: 1,
            operation_id: catalog_operation_id(request.caller, &request.key)?,
            request: request.clone(),
            request_digest: request.identity()?,
            index_id: setup_index_id(request)?,
            source_ids,
            stage: SetupStage::Reserved,
            catalog_revision: state.revision.next()?,
            source_revision,
            preparation: None,
            completion: None,
            legacy_adoption,
            generated_files,
        };
        // Reserve enough encoded space for the largest terminal receipt before
        // accepting this metadata intent or authorizing any filesystem effects.
        let mut largest = receipt.clone();
        largest.preparation = Some(PreparationEvidence {
            digest: Sha256Digest::from_bytes([255; 32]),
            storage_identity: Sha256Digest::from_bytes([255; 32]),
            source_configuration_digest: Sha256Digest::from_bytes([255; 32]),
            review: SetupPreparationReview {
                expected_catalog_revision: u64::try_from(i64::MAX - 1)?.try_into()?,
                expected_source_revision: source_revision,
            },
            legacy_adoption,
        });
        largest.completion = Some(SetupCompletion {
            prepared_digest: Sha256Digest::from_bytes([255; 32]),
            expected_catalog_revision: u64::try_from(i64::MAX - 1)?.try_into()?,
            expected_source_revision: source_revision,
            legacy_adoption: legacy_adoption.map(|plan| {
                airk_core::catalog_legacy_adoption::LegacyAdoptionPublication {
                    schema: 1,
                    plan_digest: plan,
                    archive_inventory_sha256: Sha256Digest::from_bytes([255; 32]),
                    original_publication_sha256: Sha256Digest::from_bytes([255; 32]),
                    current: airk_core::identity::RevisionToken {
                        incarnation: Incarnation::from_bytes([255; 16]),
                        generation: u64::MAX,
                        revision: Sha256Digest::from_bytes([255; 32]),
                    },
                    resource_sha256: Sha256Digest::from_bytes([255; 32]),
                    compatibility_sha256: Sha256Digest::from_bytes([255; 32]),
                }
            }),
            exclusions: receipt
                .policy()?
                .map(|policy| {
                    anyhow::Ok(SetupPolicyAdmission {
                        job: Sha256Digest::from_bytes([255; 32]),
                        policy_digest: policy.identity()?,
                    })
                })
                .transpose()?,
        });
        largest.stage = SetupStage::Ready;
        largest.catalog_revision = largest
            .completion
            .as_ref()
            .unwrap()
            .expected_catalog_revision
            .next()?;
        largest.source_revision = source_revision.next()?;
        largest.validate()?;
        if let Some(plan_digest) = legacy_adoption {
            airk_core::catalog_legacy_adoption::LegacyAdoptionReceipt {
                schema: 1,
                plan_digest,
                setup: largest.clone(),
            }
            .validate()?;
        }
        let saved = SavedSetup::new(receipt, reviewed)?;
        let bytes = saved.encode()?;
        let receipt = saved.receipt;
        tx.execute(
            "INSERT INTO index_operation_receipts VALUES(?1,?2,'reserved',?3,?4)",
            params![
                receipt.operation_id.to_string(),
                KIND,
                number(receipt.catalog_revision),
                bytes
            ],
        )?;
        if request.moves.is_none() {
            Self::reserve_folder(tx, root, request, &receipt)?;
        }
        ensure!(
            tx.execute(
                "UPDATE index_catalog_meta SET revision=?1 WHERE id=1 AND revision=?2",
                params![number(receipt.catalog_revision), number(state.revision)]
            )? == 1,
            "index setup catalog revision changed"
        );
        Ok(receipt)
    }

    /// The registration, definition and sources of a new folder.
    fn reserve_folder(
        tx: &rusqlite::Transaction<'_>,
        root: &Path,
        request: &IndexSetupRequest,
        receipt: &IndexSetupReceipt,
    ) -> Result<()> {
        super::super::register_project_in(
            tx,
            root,
            &request.registration,
            None,
            false,
            super::super::RegistrationAdmission::Reserved(receipt),
        )?;
        tx.execute("INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,?6,1,1,0,NULL,0,'pending_metadata')",params![receipt.index_id.to_string(),request.registration.binding.to_string(),request.registration.root,request.registration.data_root,request.registration.collection,request.name])?;
        for (source, id) in request.sources.iter().zip(&receipt.source_ids) {
            tx.execute(
                "INSERT INTO index_sources VALUES(?1,?2,?3,?4,0)",
                params![
                    id.to_string(),
                    receipt.index_id.to_string(),
                    source.canonical_path,
                    source.owner
                ],
            )?;
            for alias in &source.aliases {
                tx.execute(
                    "INSERT INTO index_source_aliases VALUES(?1,?2,?3)",
                    params![receipt.index_id.to_string(), id.to_string(), alias],
                )?;
            }
        }
        Ok(())
    }

    /// Native-only attestation after actual owned storage/source preparation.
    /// This retains pending_metadata; it cannot grant or claim indexed readiness.
    pub fn record_index_preparation(
        &mut self,
        caller: Incarnation,
        key: &RequestKey,
        request_digest: Sha256Digest,
        native: &NativeIndexPreparation,
    ) -> Result<IndexSetupReceipt> {
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "record_index_preparation",
        )?;
        let state = catalog(&tx)?;
        ensure!(
            state.namespace == key.namespace,
            "index setup namespace changed"
        );
        let row = saved(&tx, caller, key)?.context("index setup reservation missing")?;
        let before = &row.receipt;
        ensure!(
            before.request_digest == request_digest,
            "index setup request digest changed"
        );
        let evidence = native.evidence(&before.request)?;
        ensure!(
            evidence.legacy_adoption == before.legacy_adoption,
            "native preparation changed reserved adoption intent"
        );
        if let Some(previous) = &before.preparation {
            ensure!(
                previous == &evidence,
                "native preparation changed after acknowledgement"
            );
            return Ok(before.clone());
        }
        no_pending_fence(&tx)?;
        ensure!(
            state.revision == evidence.review.expected_catalog_revision
                && before.source_revision == evidence.review.expected_source_revision,
            "native preparation review is stale"
        );
        reserved_sources(&tx, before)?;
        super::super::source_isolation::validate(
            &tx,
            &self.root,
            &before.request.registration,
            &additional(&before.request),
        )?;
        let mut after = row.clone();
        after.receipt.preparation = Some(evidence);
        after.receipt.stage = SetupStage::Prepared;
        replace(&tx, &row, &after)?;
        tx.commit()?;
        Ok(after.receipt)
    }

    /// Ready means native source/storage metadata is admitted. Publication and
    /// semantic readiness are separate; the ordinary saved setup jobs run later.
    /// A new folder is read by itself: setup puts it into no group. `policy` is
    /// the job of the reviewed exclusions. An exact retry finds the receipt.
    pub fn complete_index_setup(
        &mut self,
        caller: Incarnation,
        key: &RequestKey,
        request_digest: Sha256Digest,
        completion: &SetupCompletion,
        policy: Option<&ConfigurationWork>,
    ) -> Result<IndexSetupReceipt> {
        ensure!(
            completion.legacy_adoption.is_none(),
            "ordinary setup cannot supply a legacy adoption publication"
        );
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "complete_index_setup",
        )?;
        let state = catalog(&tx)?;
        ensure!(
            state.namespace == key.namespace,
            "index setup namespace changed"
        );
        let row = saved(&tx, caller, key)?.context("index setup reservation missing")?;
        let before = &row.receipt;
        ensure!(
            before.request_digest == request_digest,
            "index setup request digest changed"
        );
        ensure!(
            before
                .preparation
                .as_ref()
                .is_none_or(|p| p.legacy_adoption.is_none()),
            "legacy adoption requires its native publication completion"
        );
        if let Some(previous) = &before.completion {
            ensure!(
                previous == completion,
                "index setup completion request changed"
            );
            return Ok(before.clone());
        }
        no_pending_fence(&tx)?;
        ensure!(
            before.stage == SetupStage::Prepared
                && before
                    .preparation
                    .as_ref()
                    .is_some_and(|evidence| evidence.digest == completion.prepared_digest),
            "index setup lacks its actual native preparation"
        );
        ensure!(
            state.revision == completion.expected_catalog_revision
                && before.source_revision == completion.expected_source_revision,
            "index setup completion review is stale"
        );
        reserved_sources(&tx, before)?;
        super::super::source_isolation::validate(
            &tx,
            &self.root,
            &before.request.registration,
            &additional(&before.request),
        )?;
        let mut after = before.clone();
        after.stage = SetupStage::Ready;
        after.completion = Some(completion.clone());
        after.catalog_revision = state.revision.next()?;
        after.source_revision = before.source_revision.next()?;
        after.validate()?;
        // A change that AIRK made for the size stays the only one until a complete
        // scan, and a move is none. The switch deletes the policy that says so.
        // The folders that its exclusions remember move with them.
        let moved = match before.request.moves {
            Some(_) => super::policy::snapshot(&tx, after.index_id)?,
            None => None,
        };
        if before.request.moves.is_some() {
            switch_storage(&tx, &self.root, before, &after)?;
        } else {
            ensure!(tx.execute("UPDATE index_definitions SET source_import_state='complete',source_revision=?1 WHERE id=?2 AND source_revision=?3 AND source_import_state='pending_metadata' AND tombstone=0",params![number(after.source_revision),after.index_id.to_string(),number(before.source_revision)])? == 1, "index setup source revision changed");
            tx.execute(
                "UPDATE index_sources SET enabled=1 WHERE index_id=?1",
                [after.index_id.to_string()],
            )?;
        }
        let beside = moved.map_or_else(super::policy::Beside::default, |old| {
            let remembered = match policy.map(|work| &work.request.configuration) {
                Some(
                    airk_core::service_configuration::ProjectConfiguration::ApplySourcePolicy {
                        policy: new,
                        ..
                    },
                ) => airk_core::remembered_folders::carried_over(&old.remembered, &old.policy, new),
                _ => Vec::new(),
            };
            super::policy::Beside {
                size_adjustment_open: old.size_adjustment_open,
                remembered,
            }
        });
        super::policy::admit_setup(&tx, &after, policy, beside)?;
        if let Some(reviewed) = &row.reviewed {
            super::remembered::keep_new_folders(&tx, after.index_id, reviewed)?;
        }
        super::super::schedule_project_setup(
            &tx,
            before.request.registration.binding,
            before.request.setup_watch,
        )?;
        if let Some(moves) = before.request.moves {
            super::super::unregistration::release(
                &tx,
                moves.from,
                None,
                &super::super::project_removal::moved_guard(moves.index_id),
            )?;
        }
        let after = SavedSetup::new(after, None)?;
        replace(&tx, &row, &after)?;
        let after = after.receipt;
        ensure!(
            tx.execute(
                "UPDATE index_catalog_meta SET revision=?1 WHERE id=1 AND revision=?2",
                params![number(after.catalog_revision), number(state.revision)]
            )? == 1,
            "index setup catalog revision changed"
        );
        tx.commit()?;
        Ok(after)
    }
}

#[cfg(test)]
mod tests;

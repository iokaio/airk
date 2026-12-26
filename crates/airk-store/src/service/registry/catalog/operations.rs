// SPDX-License-Identifier: Apache-2.0
//! Normal catalog transactions, separate from the upgrade-stage import adapter.
use super::{
    IndexPurgeRefused, ServiceRegistry, availability, groups,
    look::{Disk, Look},
    state, validate_existing,
};
use airk_core::{
    catalog_fences::MAX_FENCE_BYTES,
    catalog_management::*,
    group_rules::GroupRuleDraft,
    identity::{Incarnation, Sha256Digest},
    index_catalog::*,
    service::{ProjectRegistration, RequestKey},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};

mod fences;

pub struct GroupExclusionProbe {
    pub at: airk_core::location_selection::Location,
    pub root: std::path::PathBuf,
    pub witness: airk_core::group_rules::RootWitness,
    pub spelling: Option<(String, airk_core::group_rules::RootWitness)>,
}
pub use fences::{
    CatalogFenceAbsence, CatalogFenceProof, CatalogFenceUnpreparedAbsence, CatalogSavedObservation,
    FenceConfirmation, FenceConfirmationMethod, FenceIntent, FenceObservation, FencePlan,
    FencePreparation, FencePrepareRejected, FenceStage, FenceTarget, FencedReceipt,
    WorkerDrainObligation, WorkerFenceConfirmation, WorkerFenceConfirmationMethod,
    WorkerProviderHistory, WorkerProviderObligation,
};

/// Canonical native operation identity; calculating this does not reserve a receipt.
pub fn catalog_operation_id(caller: Incarnation, key: &RequestKey) -> Result<Incarnation> {
    operation_id(caller, key)
}

fn revision(value: i64) -> Result<CatalogRevision> {
    u64::try_from(value)?.try_into()
}
fn number(value: CatalogRevision) -> i64 {
    i64::try_from(value.get()).expect("CatalogRevision validates the signed SQLite range")
}
// Public projection refuses unsafe historical records. Private mutation and
// recovery readers must still be able to inspect those original rows.
fn require_public_catalog_item(item: &CatalogItem) -> Result<()> {
    let allowed = match item {
        CatalogItem::Index(index) => {
            !airk_core::source_policy::source_root_is_reserved(&index.backing.root)
                && !airk_core::source_policy::retained_agent_edit_path(&index.backing.data_root)
        }
        CatalogItem::Source(source) => {
            !airk_core::source_policy::source_root_is_reserved(&source.canonical_path)
        }
        _ => true,
    };
    ensure!(allowed, airk_core::scoped_reads::ScopeReadRefused);
    Ok(())
}
pub(super) fn ready(db: &Connection) -> Result<super::CatalogState> {
    validate_existing(db)?;
    let current = state(db)?;
    ensure!(
        current.activated,
        "normal catalog management requires qualified activation"
    );
    Ok(current)
}
fn operation_id(caller: Incarnation, key: &RequestKey) -> Result<Incarnation> {
    airk_core::catalog_management::catalog_operation_id(caller, key)
}
fn saved(db: &Connection, caller: Incarnation, key: &RequestKey) -> Result<Option<CatalogReceipt>> {
    if let Some(observation) = fences::observation(db, caller, key)? {
        return match observation {
            FenceObservation::Applied(receipt) => Ok(Some(receipt.metadata)),
            FenceObservation::Pending(_) => {
                anyhow::bail!("catalog mutation awaits its native authority fence")
            }
        };
    }
    let payload: Option<Vec<u8>> = db.query_row("SELECT substr(payload,1,16385) FROM index_operation_receipts WHERE id=?1 AND kind='catalog_management'",[operation_id(caller,key)?.to_string()],|r|r.get(0)).optional()?;
    payload
        .map(|bytes| {
            ensure!(
                bytes.len() <= MAX_RECEIPT_BYTES,
                "catalog receipt exceeds bound"
            );
            let receipt: CatalogReceipt = serde_json::from_slice(&bytes)?;
            ensure!(
                receipt.schema == 1
                    && receipt.caller == caller
                    && receipt.key == *key
                    && receipt.operation_id == operation_id(caller, key)?,
                "catalog receipt identity conflict"
            );
            Ok(receipt)
        })
        .transpose()
}
fn current_key(db: &Connection, key: &RequestKey) -> Result<()> {
    let (namespace, epoch): (String, i64) = db.query_row(
        "SELECT incarnation,request_epoch FROM service_meta WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    ensure!(
        namespace == key.namespace.to_string() && u64::try_from(epoch)? == key.epoch,
        "catalog request key expired"
    );
    Ok(())
}
fn strings(db: &Connection, sql: &str, id: &str) -> Result<Vec<String>> {
    let mut stmt = db.prepare(sql)?;
    Ok(stmt
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}
pub(super) fn project_record(db: &Connection, id: &str) -> Result<QueryProject> {
    let (name, definition, scope, defaults): (String, i64, i64, i64) = db.query_row(
        "SELECT name,definition_revision,scope_revision,defaults_revision FROM query_projects WHERE id=?1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let project = QueryProject {
        id: id.parse()?,
        name,
        definition_revision: revision(definition)?,
        scope_revision: revision(scope)?,
        defaults_revision: revision(defaults)?,
        default_indexes: strings(
            db,
            "SELECT index_id FROM project_default_indexes WHERE project_id=?1 ORDER BY index_id",
            id,
        )?
        .into_iter()
        .map(|id| id.parse())
        .collect::<Result<_>>()?,
        group: groups::summary(db, id)?,
        description: super::descriptions::load(
            db,
            super::descriptions::DescriptionKind::Project,
            id,
        )?,
    };
    project.validate()?;
    Ok(project)
}
fn item(db: &Connection, kind: CatalogKind, id: &str) -> Result<CatalogItem> {
    Ok(match kind {
        CatalogKind::Projects => CatalogItem::Project(project_record(db, id)?),
        CatalogKind::Availability => CatalogItem::Availability(availability::load(db, id)?),
        CatalogKind::Indexes => {
            let (name,root,data,collection,a,b,epoch,digest,tombstone,import):(String,String,String,String,i64,i64,i64,Option<String>,bool,String)=db.query_row("SELECT name,backing_root,data_root,collection,definition_revision,source_revision,policy_epoch,policy_digest,tombstone,source_import_state FROM index_definitions WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?)))?;
            let backing = ProjectRegistration::new(root, data, collection)?;
            let index_data = if tombstone {
                super::super::project_removal::removed_index_data(db, id.parse()?, backing.binding)?
            } else {
                None
            };
            let value = IndexDefinition {
                id: id.parse()?,
                name,
                backing,
                definition_revision: revision(a)?,
                source_revision: revision(b)?,
                policy: if epoch == 0 {
                    None
                } else {
                    Some(PolicyReference {
                        epoch: revision(epoch)?,
                        digest: digest.context("missing policy digest")?.parse()?,
                    })
                },
                tombstone,
                source_import: match import.as_str() {
                    "complete" => SourceImportState::Complete,
                    "pending_metadata" => SourceImportState::PendingMetadata,
                    _ => anyhow::bail!("invalid source import"),
                },
                description: super::descriptions::load(
                    db,
                    super::descriptions::DescriptionKind::Index,
                    id,
                )?,
                index_data,
            };
            value.validate()?;
            CatalogItem::Index(value)
        }
        CatalogKind::Memberships => {
            let (p, i) = id.split_once('/').context("invalid membership cursor")?;
            CatalogItem::Membership(groups::member(db, p, i)?)
        }
        CatalogKind::Contexts => {
            let (host, key, kind, name, rev): (String, String, String, String, i64) = db
                .query_row(
                    "SELECT host,context_key,kind,name,revision FROM index_contexts WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )?;
            let value=ContextChoices{id:id.parse()?,host:host.parse()?,key:key.parse()?,kind:serde_json::from_value(kind.into())?,name,revision:revision(rev)?,project_ids:strings(db,"SELECT project_id FROM context_projects WHERE context_id=?1 ORDER BY project_id",id)?.into_iter().map(|s|s.parse()).collect::<Result<_>>()?,index_ids:strings(db,"SELECT index_id FROM context_default_indexes WHERE context_id=?1 ORDER BY index_id",id)?.into_iter().map(|s|s.parse()).collect::<Result<_>>()?};
            value.validate()?;
            CatalogItem::Context(value)
        }
        CatalogKind::Sources => {
            let (index, path, owner, enabled): (String, String, bool, bool) = db.query_row(
                "SELECT index_id,canonical_path,owner,enabled FROM index_sources WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
            let aliases = strings(
                db,
                "SELECT alias FROM index_source_aliases WHERE source_id=?1 ORDER BY alias",
                id,
            )?;
            ensure!(
                path.len() <= 32768
                    && !path.is_empty()
                    && aliases.len() <= 16
                    && aliases.iter().all(|a| !a.is_empty() && a.len() <= 128),
                "invalid catalog source metadata"
            );
            CatalogItem::Source(CatalogSource {
                id: id.parse()?,
                index_id: index.parse()?,
                canonical_path: path,
                owner,
                enabled,
                aliases,
            })
        }
    })
}
fn target(op: &CatalogOperation) -> (CatalogKind, String) {
    match op {
        CatalogOperation::CreateGroup { id, .. }
        | CatalogOperation::SetGroupRules { id, .. }
        | CatalogOperation::RenameProject { id, .. }
        | CatalogOperation::SetProjectDescription { id, .. }
        | CatalogOperation::DeleteProject { id, .. } => (CatalogKind::Projects, id.to_string()),
        CatalogOperation::RenameIndex { id, .. }
        | CatalogOperation::SetIndexDescription { id, .. }
        | CatalogOperation::ChangeIndexPolicy { id, .. }
        | CatalogOperation::BeginIndexSourceChange { id, .. }
        | CatalogOperation::CompleteIndexSourceChange { id, .. }
        | CatalogOperation::RetireIndex { id, .. }
        | CatalogOperation::PurgeIndex { id, .. } => (CatalogKind::Indexes, id.to_string()),
        CatalogOperation::SetAgentAvailability { id, .. } => {
            (CatalogKind::Availability, id.to_string())
        }
        CatalogOperation::SetProjectDefaults { project_id, .. } => {
            (CatalogKind::Projects, project_id.to_string())
        }
        CatalogOperation::SetContext { context, .. } => {
            (CatalogKind::Contexts, context.id.to_string())
        }
        CatalogOperation::DeleteContext { id, .. } => (CatalogKind::Contexts, id.to_string()),
    }
}
fn optional_item(db: &Connection, kind: CatalogKind, id: &str) -> Result<Vec<CatalogItem>> {
    match item(db, kind, id) {
        Ok(value) => Ok(vec![value]),
        Err(e)
            if e.downcast_ref::<rusqlite::Error>()
                .is_some_and(|e| matches!(e, rusqlite::Error::QueryReturnedNoRows)) =>
        {
            Ok(vec![])
        }
        Err(e) => Err(e),
    }
}
fn changed(count: usize) -> Result<()> {
    ensure!(count == 1, "catalog review is stale or target unavailable");
    Ok(())
}
pub(super) fn index_record(db: &Connection, index: IndexId) -> Result<IndexDefinition> {
    let CatalogItem::Index(value) = item(db, CatalogKind::Indexes, &index.to_string())? else {
        unreachable!()
    };
    Ok(value)
}
fn index_ready(db: &Connection, index: IndexId) -> Result<IndexDefinition> {
    let value = index_record(db, index)?;
    ensure!(
        !value.tombstone && value.source_import == SourceImportState::Complete,
        "index source metadata unavailable"
    );
    Ok(value)
}
/// The removed folder whose retained index files a purge deletes.
fn purgeable(
    db: &Connection,
    index: IndexId,
    expected: CatalogRevision,
) -> Result<IndexDefinition> {
    let Some(CatalogItem::Index(value)) =
        optional_item(db, CatalogKind::Indexes, &index.to_string())?.pop()
    else {
        anyhow::bail!(IndexPurgeRefused::AlreadyPurged);
    };
    ensure!(value.tombstone, IndexPurgeRefused::NotRemoved);
    match value.index_data {
        Some(RemovedIndexData::Retained) => (),
        Some(RemovedIndexData::Purging) => anyhow::bail!(IndexPurgeRefused::Pending),
        None => anyhow::bail!(IndexPurgeRefused::AlreadyPurged),
    }
    ensure!(
        value.definition_revision == expected,
        FencePrepareRejected::StaleReview
    );
    Ok(value)
}
/// The groups and window defaults that name a folder, subject to the byte budget
/// of the preview. Refuse oversize; never select a subset.
pub(super) fn folder_reference_targets(
    db: &Connection,
    index: IndexId,
) -> Result<Vec<(CatalogKind, String)>> {
    let mut targets: Vec<_> = groups::groups_of(db, index)?
        .into_iter()
        .map(|group| (CatalogKind::Projects, group.to_string()))
        .collect();
    let contexts = strings(
        db,
        "SELECT context_id FROM context_default_indexes WHERE index_id=?1 ORDER BY context_id LIMIT 1025",
        &index.to_string(),
    )?;
    ensure!(
        contexts.len() <= 1024,
        "folder context census exceeds bound"
    );
    targets.extend(
        contexts
            .into_iter()
            .map(|context| (CatalogKind::Contexts, context)),
    );
    Ok(targets)
}

/// A fenced change holds the reviewed catalog revision until it is applied.
pub(super) fn pending_change(db: &Connection) -> Result<bool> {
    fences::pending(db)
}

/// Preview runs the same path inside the owning savepoint and rolls back.
pub(super) fn mutate(
    db: &Connection,
    request: &CatalogRequest,
    runtime: &std::path::Path,
    look: &Look,
    mode: super::super::background::audit::automatic::FolderChangeWorkMode,
) -> Result<()> {
    let op = &request.operation;
    match op {
        // U105: the definition revision fences the edit; the first set
        // installs the description layer in this transaction.
        CatalogOperation::SetIndexDescription{id,expected_definition_revision,description}=>{
            changed(db.execute("UPDATE index_definitions SET definition_revision=?1 WHERE id=?2 AND definition_revision=?3 AND tombstone=0",params![number(expected_definition_revision.next()?),id.to_string(),number(*expected_definition_revision)])?)?;
            super::descriptions::store(db,super::descriptions::DescriptionKind::Index,&id.to_string(),description.as_deref())?;
        }
        CatalogOperation::SetProjectDescription{id,expected_definition_revision,description}=>{
            changed(db.execute("UPDATE query_projects SET definition_revision=?1 WHERE id=?2 AND definition_revision=?3",params![number(expected_definition_revision.next()?),id.to_string(),number(*expected_definition_revision)])?)?;
            super::descriptions::store(db,super::descriptions::DescriptionKind::Project,&id.to_string(),description.as_deref())?;
        }
        CatalogOperation::ChangeIndexPolicy { .. } => super::policy::mutate(db,request,mode)?,
        CatalogOperation::BeginIndexSourceChange {..}
        | CatalogOperation::CompleteIndexSourceChange {..}
        | CatalogOperation::RetireIndex {..} => super::source_change::mutate(db,request,runtime,mode)?,
        // The definition keeps its revision: its retirement evidence names it.
        CatalogOperation::PurgeIndex { id, expected_definition_revision } => {
            let index = purgeable(db, *id, *expected_definition_revision)?;
            super::super::project_removal::begin_purge(db, *id, index.backing.binding)?;
        }
        CatalogOperation::CreateGroup { id, name, rules } => create_group(db, *id, name, rules)?,
        CatalogOperation::SetGroupRules { id, expected_scope_revision, rules } => {
            changed(db.execute("UPDATE query_projects SET scope_revision=?1 WHERE id=?2 AND scope_revision=?3",params![number(expected_scope_revision.next()?),id.to_string(),number(*expected_scope_revision)])?)?;
            groups::replace(db, *id, rules)?;
        }
        CatalogOperation::SetAgentAvailability { id, expected_revision, enabled, exclusions } => {
            index_ready(db, *id)?;
            availability::set(
                db,
                *id,
                *expected_revision,
                *enabled,
                exclusions,
                Disk::Seen(look),
            )?;
        }
        CatalogOperation::RenameProject{id,expected_definition_revision,name}=>changed(db.execute("UPDATE query_projects SET name=?1,definition_revision=?2 WHERE id=?3 AND definition_revision=?4",params![name,number(expected_definition_revision.next()?),id.to_string(),number(*expected_definition_revision)])?)?,
        CatalogOperation::RenameIndex { id, expected_definition_revision, name } => {
            super::require_index_name_available(db, name, Some(*id), None)?;
            changed(db.execute("UPDATE index_definitions SET name=?1,definition_revision=?2 WHERE id=?3 AND definition_revision=?4 AND tombstone=0",params![name,number(expected_definition_revision.next()?),id.to_string(),number(*expected_definition_revision)])?)?;
        }
        CatalogOperation::DeleteProject{id,expected_definition_revision,expected_scope_revision,expected_defaults_revision}=>{
            // Context joins/defaults are preferences. Deleting a Project cannot leave
            // implicit defaults for a no-longer-selected Project.
            let contexts=strings(db,"SELECT context_id FROM context_projects WHERE project_id=?1 ORDER BY context_id",&id.to_string())?;
            changed(db.execute("DELETE FROM query_projects WHERE id=?1 AND definition_revision=?2 AND scope_revision=?3 AND defaults_revision=?4",params![id.to_string(),number(*expected_definition_revision),number(*expected_scope_revision),number(*expected_defaults_revision)])?)?;
            for c in contexts {
                db.execute("DELETE FROM context_default_indexes WHERE context_id=?1 AND NOT EXISTS(SELECT 1 FROM context_projects cp JOIN group_rules r ON r.project_id=cp.project_id WHERE cp.context_id=context_default_indexes.context_id AND r.index_id=context_default_indexes.index_id AND r.mode<>'exclude')",[&c])?;
                changed(db.execute("UPDATE index_contexts SET revision=revision+1 WHERE id=?1 AND revision<9223372036854775807",[c])?)?;
            }
        }
        CatalogOperation::SetProjectDefaults{project_id,expected_defaults_revision,index_ids}=>{
            changed(db.execute("UPDATE query_projects SET defaults_revision=?1 WHERE id=?2 AND defaults_revision=?3",params![number(expected_defaults_revision.next()?),project_id.to_string(),number(*expected_defaults_revision)])?)?;
            db.execute("DELETE FROM project_default_indexes WHERE project_id=?1",[project_id.to_string()])?;
            for id in index_ids {index_ready(db,*id)?;ensure!(groups::includes(db,*project_id,*id)?,"group default outside the group");db.execute("INSERT INTO project_default_indexes VALUES(?1,?2)",params![project_id.to_string(),id.to_string()])?;}
        }
        CatalogOperation::SetContext{context:c,expected_revision}=>{
            let kind=serde_json::to_value(c.kind)?.as_str().context("invalid context kind")?.to_owned();
            if let Some(old)=expected_revision {
                changed(db.execute("UPDATE index_contexts SET kind=?1,name=?2,revision=?3 WHERE id=?4 AND revision=?5 AND host=?6 AND context_key=?7",params![kind,c.name,number(c.revision),c.id.to_string(),number(*old),c.host.to_string(),c.key.to_string()])?)?;
                db.execute("DELETE FROM context_projects WHERE context_id=?1",[c.id.to_string()])?;db.execute("DELETE FROM context_default_indexes WHERE context_id=?1",[c.id.to_string()])?;
            }else{db.execute("INSERT INTO index_contexts VALUES(?1,?2,?3,?4,?5,?6)",params![c.id.to_string(),c.host.to_string(),c.key.to_string(),kind,c.name,number(c.revision)])?;}
            for p in &c.project_ids {db.execute("INSERT INTO context_projects VALUES(?1,?2)",params![c.id.to_string(),p.to_string()])?;}
            for i in &c.index_ids {
                index_ready(db,*i)?;
                let allowed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM context_projects cp JOIN group_rules r ON r.project_id=cp.project_id WHERE cp.context_id=?1 AND r.index_id=?2 AND r.mode<>'exclude')",params![c.id.to_string(),i.to_string()],|r|r.get(0))?;
                ensure!(allowed,"context default outside selected Projects");db.execute("INSERT INTO context_default_indexes VALUES(?1,?2)",params![c.id.to_string(),i.to_string()])?;
            }
        }
        CatalogOperation::DeleteContext{id,expected_revision}=>changed(db.execute("DELETE FROM index_contexts WHERE id=?1 AND revision=?2",params![id.to_string(),number(*expected_revision)])?)?,
    }
    Ok(())
}
fn create_group(
    db: &Connection,
    id: QueryProjectId,
    name: &str,
    rules: &[GroupRuleDraft],
) -> Result<()> {
    db.execute(
        "INSERT INTO query_projects VALUES(?1,?2,1,1,1)",
        params![id.to_string(), name],
    )?;
    groups::replace(db, id, rules)
}

fn fence(op: &CatalogOperation) -> bool {
    op.requires_authority_fence()
}
/// One side of a preview. Both sides and the operation fit its byte bound.
const MAX_REVIEW_BYTES: usize = 64 * 1024;

fn preview(
    db: &Connection,
    r: &CatalogRequest,
    runtime: &std::path::Path,
    look: Option<&Look>,
) -> Result<CatalogPreview> {
    preview_reserved(
        db,
        r,
        None,
        runtime,
        look,
        Effect::Discard,
        super::super::background::audit::automatic::FolderChangeWorkMode::Preview,
    )
}

fn preview_for_fence(
    db: &Connection,
    r: &CatalogRequest,
    runtime: &std::path::Path,
    look: Option<&Look>,
) -> Result<CatalogPreview> {
    preview_reserved(
        db,
        r,
        None,
        runtime,
        look,
        Effect::Discard,
        super::super::background::audit::automatic::FolderChangeWorkMode::PrepareFence,
    )
}

/// Whether the mutation that a preview describes stays in the transaction.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    /// A preview only: nothing is written.
    Discard,
    /// An apply: the rows that the preview describes are the rows that commit.
    /// The roots, witnesses and impact are observed once, so the write cannot
    /// differ from what the owner reviewed.
    Keep,
}

/// Apply the mutation of `r` and keep it when its preview is the one the owner
/// confirmed. Any difference is a stale review, and the caller's transaction
/// then rolls back with nothing written.
pub(super) fn apply_reviewed(
    db: &Connection,
    r: &CatalogRequest,
    reserved: Option<Incarnation>,
    runtime: &std::path::Path,
    look: Option<&Look>,
    confirmed: Sha256Digest,
) -> Result<CatalogPreview> {
    let reviewed = preview_reserved(
        db,
        r,
        reserved,
        runtime,
        look,
        Effect::Keep,
        super::super::background::audit::automatic::FolderChangeWorkMode::Apply,
    )?;
    ensure!(
        reviewed.identity()? == confirmed,
        FencePrepareRejected::StaleReview
    );
    Ok(reviewed)
}

// A test runs this once inside the next apply, after its transaction began
// and before it observes anything, to change what the apply observes.
#[cfg(test)]
thread_local! {
    pub(super) static IN_APPLY: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

fn preview_reserved(
    db: &Connection,
    r: &CatalogRequest,
    reserved: Option<Incarnation>,
    runtime: &std::path::Path,
    look: Option<&Look>,
    effect: Effect,
    mode: super::super::background::audit::automatic::FolderChangeWorkMode,
) -> Result<CatalogPreview> {
    #[cfg(test)]
    if matches!(effect, Effect::Keep) {
        IN_APPLY.with(|hook| hook.borrow_mut().take().map(|hook| hook()));
    }
    r.validate()?;
    let current = ready(db)?;
    // An already reserved exact native intent retains admission across request
    // epoch rotation. Public previews and new operations still require a live key.
    if reserved.is_none() {
        current_key(db, &r.key)?;
    } else {
        ensure!(
            current.namespace == r.key.namespace,
            "catalog fence namespace changed"
        );
    }
    if current.revision != r.expected_catalog_revision {
        if reserved.is_none() {
            anyhow::bail!(FencePrepareRejected::StaleReview);
        }
        anyhow::bail!("catalog review stale");
    }
    let receipts: i64 =
        db.query_row("SELECT count(*) FROM index_operation_receipts", [], |row| {
            row.get(0)
        })?;
    let owns_slot = if let Some(id) = reserved {
        db.query_row("SELECT EXISTS(SELECT 1 FROM index_operation_receipts WHERE id=?1 AND kind='catalog_management_fenced' AND stage='fenced')", [id.to_string()], |row| row.get::<_, bool>(0))?
    } else {
        false
    };
    if !(receipts < 1024 || receipts == 1024 && owns_slot) {
        if reserved.is_none() {
            anyhow::bail!(FencePrepareRejected::Capacity);
        }
        anyhow::bail!("catalog receipt capacity exceeded");
    }
    encoded_size(
        &CatalogReceipt {
            schema: 1,
            operation_id: operation_id(r.caller, &r.key)?,
            caller: r.caller,
            key: r.key.clone(),
            request_digest: r.identity()?,
            catalog_revision: current.revision.next()?,
            authority_fence_required: fence(&r.operation),
        },
        MAX_RECEIPT_BYTES,
    )?;
    let (kind, id) = target(&r.operation);
    let mut targets = vec![(kind, id)];
    if let CatalogOperation::RetireIndex { id, .. }
    | CatalogOperation::CompleteIndexSourceChange { id, .. } = &r.operation
    {
        targets.extend(folder_reference_targets(db, *id)?);
    }
    let project = match &r.operation {
        CatalogOperation::DeleteProject { id, .. }
        | CatalogOperation::SetGroupRules { id, .. }
        | CatalogOperation::CreateGroup { id, .. } => Some(id.to_string()),
        _ => None,
    };
    if let Some(project) = &project {
        let contexts = strings(
            db,
            "SELECT context_id FROM context_projects WHERE project_id=?1 ORDER BY context_id LIMIT 33",
            project,
        )?;
        ensure!(
            contexts.len() <= 32,
            "affected contexts exceed bounded review capacity"
        );
        targets.extend(
            contexts
                .into_iter()
                .map(|context| (CatalogKind::Contexts, context)),
        );
    }
    // Both sides of a rule edit are complete: the folders before and after.
    let rule_sets = |after: &mut Vec<CatalogItem>| -> Result<()> {
        if let Some(project) = &project {
            for index in strings(
                db,
                "SELECT DISTINCT index_id FROM group_rules WHERE project_id=?1 ORDER BY index_id",
                project,
            )? {
                after.push(CatalogItem::Membership(groups::member(
                    db, project, &index,
                )?));
            }
        }
        encoded_size(after, MAX_REVIEW_BYTES)?;
        Ok(())
    };
    let mut before = Vec::new();
    for (k, id) in &targets {
        before.extend(optional_item(db, *k, id)?);
        encoded_size(&before, MAX_REVIEW_BYTES)?;
    }
    rule_sets(&mut before)?;
    let source_policy_impact = super::policy::impact(db, r)?;
    let nothing = Look::default();
    let look = look.unwrap_or(&nothing);
    // Turning a folder off is described and applied from the saved rows alone.
    // Turning it on depends on the directories, which were looked at before this
    // transaction began.
    let disk = match r.operation.enables_agents() {
        Some((id, exclusions)) => {
            look.require(&availability::wanted_to_enable(db, id, exclusions)?)?;
            Some(Disk::Seen(look))
        }
        None => None,
    };
    let limited = match &r.operation {
        CatalogOperation::SetAgentAvailability { id, .. } => {
            Some((*id, availability::snapshot(db, disk)?))
        }
        _ => None,
    };
    let retained_index = match &r.operation {
        CatalogOperation::PurgeIndex {
            id,
            expected_definition_revision,
        } => super::super::project_removal::retained_storage(
            db,
            *id,
            &purgeable(db, *id, *expected_definition_revision)?.backing,
        )?,
        _ => Vec::new(),
    };
    // Savepoint rollback makes validation use the exact mutation path.
    db.execute_batch("SAVEPOINT catalog_preview")?;
    let result = (|| {
        mutate(db, r, runtime, look, mode)?;
        let mut after = Vec::new();
        for (k, id) in &targets {
            after.extend(optional_item(db, *k, id)?);
            encoded_size(&after, MAX_REVIEW_BYTES)?;
        }
        rule_sets(&mut after)?;
        let availability_impact = limited
            .map(|(id, before)| {
                availability::impact(db, id, &before, &availability::snapshot(db, disk)?)
            })
            .transpose()?;
        let result = CatalogPreview {
            request_digest: r.identity()?,
            catalog_revision: current.revision,
            next_revision: current.revision.next()?,
            operation: r.operation.clone(),
            before,
            after,
            authority_fence_required: fence(&r.operation),
            file_data_changes: r.operation.changes_derived_files(),
            source_policy_impact,
            availability_impact,
            retained_index,
        };
        result.identity()?;
        Ok(result)
    })();
    match (effect, &result) {
        (Effect::Keep, Ok(_)) => db.execute_batch("RELEASE catalog_preview")?,
        _ => db.execute_batch("ROLLBACK TO catalog_preview; RELEASE catalog_preview")?,
    }
    result
}
impl ServiceRegistry {
    pub fn catalog_receipt(
        &self,
        caller: Incarnation,
        key: &RequestKey,
    ) -> Result<Option<CatalogReceipt>> {
        ready(&self.connection)?;
        let result = saved(&self.connection, caller, key)?;
        if result.is_none() {
            current_key(&self.connection, key)?;
        }
        Ok(result)
    }
    pub fn catalog_preview(&mut self, request: &CatalogRequest) -> Result<CatalogPreview> {
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "catalog_preview",
        )?;
        preview(&tx, request, &self.root, self.look.as_ref())
    }
    /// A retry returns its durable metadata receipt before stale-key/review checks.
    /// Native delivery fences remain the owning adapter's responsibility.
    pub fn catalog_apply(
        &mut self,
        request: &CatalogRequest,
        expected_preview_digest: Sha256Digest,
    ) -> Result<CatalogReceipt> {
        request.validate()?;
        let tx =
            crate::service::registry::RegistryWrite::begin(&mut self.connection, "catalog_apply")?;
        ready(&tx)?;
        if let Some(receipt) = saved(&tx, request.caller, &request.key)? {
            ensure!(
                receipt.request_digest == request.identity()?,
                "catalog request key conflict"
            );
            return Ok(receipt);
        }
        ensure!(
            !matches!(
                request.operation,
                CatalogOperation::BeginIndexSourceChange { .. }
                    | CatalogOperation::CompleteIndexSourceChange { .. }
                    | CatalogOperation::RetireIndex { .. }
                    | CatalogOperation::ChangeIndexPolicy { .. }
            ),
            "source changes require their native fence/effect adapter"
        );
        fences::require_no_pending(&tx)?;
        let reviewed = apply_reviewed(
            &tx,
            request,
            None,
            &self.root,
            self.look.as_ref(),
            expected_preview_digest,
        )?;
        let receipt = CatalogReceipt {
            schema: 1,
            operation_id: operation_id(request.caller, &request.key)?,
            caller: request.caller,
            key: request.key.clone(),
            request_digest: request.identity()?,
            catalog_revision: reviewed.next_revision,
            authority_fence_required: reviewed.authority_fence_required,
        };
        encoded_size(&receipt, MAX_RECEIPT_BYTES)?;
        let payload = serde_json::to_vec(&receipt)?;
        // The preview checked receipt capacity before it changed anything. No
        // receipt is evicted: old uncertain requests remain reconcilable or
        // explicitly expire.
        tx.execute("INSERT INTO index_operation_receipts VALUES(?1,'catalog_management','metadata_applied',?2,?3)",params![receipt.operation_id.to_string(),number(receipt.catalog_revision),payload])?;
        changed(tx.execute(
            "UPDATE index_catalog_meta SET revision=?1 WHERE id=1 AND revision=?2",
            params![
                number(receipt.catalog_revision),
                number(request.expected_catalog_revision)
            ],
        )?)?;
        tx.commit()?;
        Ok(receipt)
    }
    /// Exact administrative read, including lookup of a previously unseen
    /// window's saved preference by its immutable host/context-key pair.
    pub fn catalog_detail(
        &mut self,
        entity: &CatalogEntity,
        expected_catalog_revision: Option<CatalogRevision>,
    ) -> Result<CatalogDetail> {
        let tx = self.read_transaction()?;
        let current = ready(&tx)?;
        ensure!(
            expected_catalog_revision.is_none_or(|r| r == current.revision),
            CatalogRevisionChanged
        );
        let target = match entity {
            CatalogEntity::Project { id } => Some((CatalogKind::Projects, id.to_string())),
            CatalogEntity::Index { id } => Some((CatalogKind::Indexes, id.to_string())),
            CatalogEntity::Membership {
                project_id,
                index_id,
            } => Some((CatalogKind::Memberships, format!("{project_id}/{index_id}"))),
            CatalogEntity::Context { id } => Some((CatalogKind::Contexts, id.to_string())),
            CatalogEntity::Source { id } => Some((CatalogKind::Sources, id.to_string())),
            CatalogEntity::Availability { index_id } => {
                Some((CatalogKind::Availability, index_id.to_string()))
            }
            CatalogEntity::ContextKey { host, key } => {
                let id: Option<String> = tx
                    .query_row(
                        "SELECT id FROM index_contexts WHERE host=?1 AND context_key=?2",
                        params![host.to_string(), key.to_string()],
                        |row| row.get(0),
                    )
                    .optional()?;
                id.map(|id| (CatalogKind::Contexts, id))
            }
        };
        let item = if let Some((kind, id)) = target {
            optional_item(&tx, kind, &id)?.pop()
        } else {
            None
        };
        let detail = CatalogDetail {
            namespace: current.namespace,
            revision: current.revision,
            item,
        };
        if let Some(item) = &detail.item {
            require_public_catalog_item(item)?;
        }
        encoded_size(&detail, MAX_PAGE_BYTES)?;
        Ok(detail)
    }
    pub fn catalog_page(&mut self, request: &CatalogPageRequest) -> Result<CatalogPage> {
        self.catalog_page_with(request, None).map(|(page, _)| page)
    }

    /// The optional questions left by the required group look. Present paths
    /// with exact spelling already have an answer.
    pub fn group_exclusion_probes(
        &self,
        request: &CatalogPageRequest,
        page: &CatalogPage,
        look: &Look,
    ) -> Result<(usize, usize, Vec<GroupExclusionProbe>)> {
        use super::root_witness::{Registered, registered};
        use airk_core::group_rules::RuleMode;
        let Some(group) = request.project_id.filter(|_| request.after.is_none()) else {
            return Ok((0, 0, Vec::new()));
        };
        let tx = self.read_transaction()?;
        let catalog = ready(&tx)?;
        ensure!(
            catalog.namespace == page.namespace && catalog.revision == page.revision,
            CatalogRevisionChanged
        );
        let index = request.index_id.map(|id| id.to_string());
        let disk = Disk::Seen(look);
        let (mut total, mut present, mut probes) = (0, 0, Vec::new());
        for rule in groups::rules(&tx, &group.to_string(), index.as_deref())? {
            if rule.mode != RuleMode::Exclude {
                continue;
            }
            total += 1;
            if rule.review.is_some() {
                continue;
            }
            let Registered::At(root) = registered(&tx, rule.at.index_id, rule.at.source_root_id)?
            else {
                continue;
            };
            if airk_core::source_policy::source_root_is_reserved(&root) {
                continue;
            }
            let root = std::path::PathBuf::from(root);
            if disk.witness(&root)? != Some(rule.reviewed_root) {
                continue;
            }
            let spelling = disk.located(&root, &rule.at.path)?;
            if spelling
                .as_ref()
                .is_some_and(|(name, _)| name == &rule.at.path)
            {
                present += 1;
            } else {
                probes.push(GroupExclusionProbe {
                    at: rule.at,
                    root,
                    witness: rule.reviewed_root,
                    spelling,
                });
            }
        }
        Ok((total, present, probes))
    }

    /// A group-filtered read with the current checks of its reviewed places.
    /// With no supplied look, a nonempty question is refused without disk I/O.
    pub fn catalog_live_group_page(&self, request: &CatalogPageRequest) -> Result<CatalogPage> {
        self.catalog_live_group_page_with_exclusion_presence(request)
            .map(|(page, _)| page)
    }

    /// Also say whether the reviewed rule set contains an exclusion, even if it
    /// falls beyond the requested page. This is internal to the owner lookup.
    pub fn catalog_live_group_page_with_exclusion_presence(
        &self,
        request: &CatalogPageRequest,
    ) -> Result<(CatalogPage, bool)> {
        ensure!(request.kind == CatalogKind::Memberships && request.project_id.is_some());
        let empty = Look::default();
        self.catalog_page_with(request, Some(self.look().unwrap_or(&empty)))
    }

    fn catalog_page_with(
        &self,
        request: &CatalogPageRequest,
        look: Option<&Look>,
    ) -> Result<(CatalogPage, bool)> {
        request.validate()?;
        let tx = self.read_transaction()?;
        let current = ready(&tx)?;
        ensure!(
            request
                .expected_catalog_revision
                .is_none_or(|r| r == current.revision),
            CatalogRevisionChanged
        );
        if let Some(c) = &request.after {
            ensure!(
                c.namespace == current.namespace,
                "catalog continuation namespace changed"
            );
        }
        let (live_reviews, has_exclusions) = match (look, request.project_id) {
            (Some(look), Some(group)) => {
                groups::live_places(&tx, Disk::Seen(look), group, request.index_id)?
            }
            _ => Default::default(),
        };
        let sql = match request.kind {
            CatalogKind::Projects => {
                "SELECT id FROM query_projects WHERE id>?1 ORDER BY id LIMIT ?2"
            }
            CatalogKind::Indexes => {
                "SELECT id FROM index_definitions WHERE id>?1 ORDER BY id LIMIT ?2"
            }
            CatalogKind::Availability => {
                "SELECT index_id FROM agent_availability WHERE index_id>?1 ORDER BY index_id LIMIT ?2"
            }
            CatalogKind::Contexts => {
                "SELECT id FROM index_contexts WHERE id>?1 ORDER BY id LIMIT ?2"
            }
            CatalogKind::Memberships => match (request.index_id, request.project_id) {
                (Some(_), Some(_)) => {
                    "SELECT DISTINCT project_id||'/'||index_id AS id FROM group_rules WHERE index_id=?3 AND project_id=?4 AND project_id||'/'||index_id>?1 ORDER BY id LIMIT ?2"
                }
                (Some(_), None) => {
                    "SELECT DISTINCT project_id||'/'||index_id AS id FROM group_rules WHERE index_id=?3 AND project_id||'/'||index_id>?1 ORDER BY id LIMIT ?2"
                }
                (None, Some(_)) => {
                    "SELECT DISTINCT project_id||'/'||index_id AS id FROM group_rules WHERE project_id=?3 AND project_id||'/'||index_id>?1 ORDER BY id LIMIT ?2"
                }
                (None, None) => {
                    "SELECT DISTINCT project_id||'/'||index_id AS id FROM group_rules WHERE project_id||'/'||index_id>?1 ORDER BY id LIMIT ?2"
                }
            },
            CatalogKind::Sources => {
                "SELECT id FROM index_sources WHERE id>?1 AND index_id=?3 ORDER BY id LIMIT ?2"
            }
        };
        let mut stmt = tx.prepare(sql)?;
        let after = request.after.as_ref().map_or("", |c| c.after.as_str());
        let maximum = i64::try_from(request.limit + 1)?;
        let mut args = vec![
            rusqlite::types::Value::Text(after.to_owned()),
            rusqlite::types::Value::Integer(maximum),
        ];
        if let Some(index) = request.index_id {
            args.push(rusqlite::types::Value::Text(index.to_string()));
        }
        if let Some(project) = request.project_id {
            args.push(rusqlite::types::Value::Text(project.to_string()));
        }
        let mut rows = stmt.query(rusqlite::params_from_iter(args))?;
        let mut ids = Vec::new();
        while let Some(row) = rows.next()? {
            ids.push(row.get::<_, String>(0)?);
        }
        let mut page = CatalogPage {
            namespace: current.namespace,
            revision: current.revision,
            items: Vec::new(),
            continuation: None,
            missing_exclusions: None,
        };
        for (position, id) in ids.iter().enumerate() {
            if position >= request.limit {
                break;
            }
            let mut value = item(&tx, request.kind, id)?;
            if let CatalogItem::Membership(member) = &mut value {
                for rule in &mut member.rules {
                    if let Some(reason) = live_reviews.get(&rule.id) {
                        rule.review = Some(*reason);
                    }
                }
            }
            require_public_catalog_item(&value)?;
            page.items.push(value);
            page.continuation = Some(CatalogCursor {
                kind: request.kind,
                index_id: request.index_id,
                project_id: request.project_id,
                namespace: current.namespace,
                revision: current.revision,
                after: id.clone(),
            });
            if encoded_size(&page, request.max_bytes).is_err() {
                page.items.pop();
                ensure!(
                    !page.items.is_empty(),
                    "catalog item exceeds requested page byte budget"
                );
                page.continuation = Some(CatalogCursor {
                    kind: request.kind,
                    index_id: request.index_id,
                    project_id: request.project_id,
                    namespace: current.namespace,
                    revision: current.revision,
                    after: ids[position - 1].clone(),
                });
                break;
            }
        }
        if page.items.len() == ids.len() {
            page.continuation = None;
        }
        encoded_size(&page, request.max_bytes)?;
        Ok((page, has_exclusions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_historical_paths(
        registry: &ServiceRegistry,
        root: &str,
        data: &str,
        source_path: &str,
    ) -> Result<(IndexId, SourceRootId)> {
        let index = IndexId::from_identity(Incarnation::from_bytes([93; 16]));
        let source = SourceRootId::from_identity(Incarnation::from_bytes([94; 16]));
        let backing = ProjectRegistration::new(root.into(), data.into(), "historical".into())?;
        registry.connection.execute("INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4',?5,'Fixture',1,1,0,NULL,0,'complete')",
            params![index.to_string(), backing.binding.to_string(), backing.root, backing.data_root, backing.collection])?;
        registry.connection.execute(
            "INSERT INTO index_sources VALUES(?1,?2,?3,1,1)",
            params![source.to_string(), index.to_string(), source_path],
        )?;
        Ok((index, source))
    }

    fn historical_retained_catalog_read_refuses(column: &str) -> Result<()> {
        let (_owner, mut registry) = setup()?;
        let archive = "/fixture/.AiRk/agent-edits/v1/private-transaction";
        let (index, source) = seed_historical_paths(
            &registry,
            if column == "root" {
                archive
            } else {
                "/fixture/source"
            },
            if column == "data" {
                archive
            } else {
                "/fixture/data"
            },
            if column == "source" {
                archive
            } else {
                "/fixture/source"
            },
        )?;
        let (kind, id, entity) = if column == "source" {
            (
                CatalogKind::Sources,
                source.to_string(),
                CatalogEntity::Source { id: source },
            )
        } else {
            (
                CatalogKind::Indexes,
                index.to_string(),
                CatalogEntity::Index { id: index },
            )
        };
        // Historical rows remain syntax-valid and available to private repair.
        let before = serde_json::to_vec(&item(&registry.connection, kind, &id)?)?;
        assert!(registry.catalog_detail(&entity, None).is_err());
        assert!(
            registry
                .catalog_page(&CatalogPageRequest {
                    kind,
                    index_id: (column == "source").then_some(index),
                    project_id: None,
                    after: None,
                    expected_catalog_revision: None,
                    limit: MAX_SELECTION,
                    max_bytes: MAX_PAGE_BYTES,
                })
                .is_err()
        );
        assert_eq!(
            serde_json::to_vec(&item(&registry.connection, kind, &id)?)?,
            before
        );
        Ok(())
    }

    #[test]
    fn historical_retained_source_is_not_public_catalog_metadata() -> Result<()> {
        historical_retained_catalog_read_refuses("source")
    }
    #[test]
    fn historical_retained_backing_root_is_not_public_catalog_metadata() -> Result<()> {
        historical_retained_catalog_read_refuses("root")
    }
    #[test]
    fn historical_retained_backing_data_is_not_public_catalog_metadata() -> Result<()> {
        historical_retained_catalog_read_refuses("data")
    }
    #[test]
    fn ordinary_catalog_reads_preserve_legacy_airk_data_assets() -> Result<()> {
        let (_owner, mut registry) = setup()?;
        let (index, _) = seed_historical_paths(
            &registry,
            "/fixture/source",
            "/fixture/.airk/index-data",
            "/fixture/source",
        )?;
        let detail = registry.catalog_detail(&CatalogEntity::Index { id: index }, None)?;
        let Some(CatalogItem::Index(value)) = detail.item else {
            panic!("index detail")
        };
        assert_eq!(value.backing.data_root, "/fixture/.airk/index-data");
        let page = registry.catalog_page(&CatalogPageRequest {
            kind: CatalogKind::Indexes,
            index_id: None,
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: MAX_SELECTION,
            max_bytes: MAX_PAGE_BYTES,
        })?;
        assert_eq!(page.items.len(), 1);
        assert!(page.continuation.is_none());
        Ok(())
    }
    #[test]
    fn exact_details_filtered_memberships_and_context_key_lookup_are_bounded() -> Result<()> {
        let (_root, mut registry) = setup()?;
        let p1 = project();
        let p2 = QueryProjectId::from_identity(Incarnation::from_bytes([9; 16]));
        for p in [p1, p2] {
            registry.connection.execute(
                "INSERT INTO query_projects VALUES(?1,'Fixture',1,1,1)",
                [p.to_string()],
            )?;
        }
        let (i1, source) = seed_index(&registry, 20)?;
        let (i2, second) = seed_index(&registry, 22)?;
        for (group, folder) in [(p1, (i1, source)), (p1, (i2, second)), (p2, (i1, source))] {
            whole_root(&registry, group, folder)?;
        }
        let request = CatalogPageRequest {
            kind: CatalogKind::Memberships,
            project_id: Some(p1),
            index_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: 1,
            max_bytes: 4096,
        };
        let page = registry.catalog_page(&request)?;
        assert_eq!(page.items.len(), 1);
        assert!(page.continuation.is_some());
        let detail = registry.catalog_detail(
            &CatalogEntity::Membership {
                project_id: p1,
                index_id: i1,
            },
            Some(page.revision),
        )?;
        assert_eq!(detail.item.as_ref(), page.items.first());
        let next = CatalogPageRequest {
            after: page.continuation,
            expected_catalog_revision: Some(page.revision),
            ..request.clone()
        };
        assert_eq!(registry.catalog_page(&next)?.items.len(), 1);
        let mut rebound = next.clone();
        rebound.project_id = Some(p2);
        assert!(registry.catalog_page(&rebound).is_err());
        let by_index = CatalogPageRequest {
            project_id: None,
            index_id: Some(i1),
            limit: 32,
            ..request.clone()
        };
        assert_eq!(registry.catalog_page(&by_index)?.items.len(), 2);
        let pair = CatalogPageRequest {
            project_id: Some(p2),
            ..by_index
        };
        assert_eq!(registry.catalog_page(&pair)?.items.len(), 1);
        for entity in [
            CatalogEntity::Project { id: p1 },
            CatalogEntity::Index { id: i1 },
            CatalogEntity::Source { id: source },
        ] {
            assert!(registry.catalog_detail(&entity, None)?.item.is_some());
        }
        assert!(
            registry
                .catalog_detail(
                    &CatalogEntity::Project {
                        id: QueryProjectId::from_identity(Incarnation::from_bytes([90; 16]))
                    },
                    None
                )?
                .item
                .is_none()
        );
        let host = Sha256Digest::from_bytes([31; 32]);
        let key = Sha256Digest::from_bytes([32; 32]);
        let lookup = CatalogEntity::ContextKey { host, key };
        assert!(registry.catalog_detail(&lookup, None)?.item.is_none());
        let context = ContextChoices {
            id: ContextId::from_identity(Incarnation::from_bytes([30; 16])),
            host,
            key,
            kind: ContextKind::Workspace,
            name: "Saved window".into(),
            revision: CatalogRevision::INITIAL,
            project_ids: vec![p1],
            index_ids: vec![i1],
        };
        let r = request_for_context(&registry, context.clone())?;
        apply(&mut registry, &r)?;
        assert_eq!(
            registry.catalog_detail(&lookup, None)?.item,
            Some(CatalogItem::Context(context.clone()))
        );
        assert_eq!(
            registry
                .catalog_detail(&CatalogEntity::Context { id: context.id }, None)?
                .item,
            Some(CatalogItem::Context(context))
        );
        assert!(
            registry
                .catalog_detail(&lookup, Some(page.revision))
                .is_err()
        );
        Ok(())
    }
    fn request_for_context(
        registry: &ServiceRegistry,
        context: ContextChoices,
    ) -> Result<CatalogRequest> {
        request(
            registry,
            91,
            CatalogOperation::SetContext {
                context,
                expected_revision: None,
            },
        )
    }
    #[test]
    fn full_receipt_capacity_refuses_without_metadata_changes() -> Result<()> {
        let (_root, mut registry) = setup()?;
        for n in 0u128..1024 {
            registry.connection.execute("INSERT INTO index_operation_receipts VALUES(?1,'fixture','metadata_applied',1,X'7b7d')",[Incarnation::from_bytes(n.to_be_bytes()).to_string()])?;
        }
        seed_group(&registry, project())?;
        let r = request(&registry, 70, rename(project(), 1, "Capacity")?)?;
        let before = state(&registry.connection)?;
        assert!(registry.catalog_preview(&r).is_err());
        assert!(
            registry
                .catalog_apply(&r, Sha256Digest::from_bytes([0; 32]))
                .is_err()
        );
        assert_eq!(state(&registry.connection)?, before);
        assert_eq!(
            project_record(&registry.connection, &project().to_string())?.name,
            "Reviewed"
        );
        Ok(())
    }
    /// Record cleanups of 23 November 2026, item 1: terminal receipts are
    /// pruned when a request epoch is issued, so the catalog keeps accepting
    /// changes beyond its 1,024-row cap; unfinished receipts survive, the
    /// newest stay answerable, and a pruned key expires instead of replaying.
    #[test]
    fn more_than_1024_catalog_mutations_succeed_and_unfinished_receipts_survive() -> Result<()> {
        let (_root, mut registry) = setup()?;
        // Unfinished work of two owners: never pruned, never counted as history.
        let completion = Incarnation::from_bytes([200; 16]).to_string();
        let foreign = Incarnation::from_bytes([201; 16]).to_string();
        registry.connection.execute(
            "INSERT INTO index_operation_receipts VALUES(?1,'catalog_source_completion','reserved',1,zeroblob(16384))",
            [&completion],
        )?;
        registry.connection.execute(
            "INSERT INTO index_operation_receipts VALUES(?1,'unknown_owner','prepared',1,X'7b7d')",
            [&foreign],
        )?;
        let caller = Incarnation::from_bytes([5; 16]);
        let mutate = |registry: &mut ServiceRegistry,
                      n: u128,
                      operation: CatalogOperation|
         -> Result<(RequestKey, CatalogReceipt)> {
            let (namespace, epoch) = registry.request_epoch()?;
            let key = RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes((n + 1000).to_be_bytes()),
            };
            let request = CatalogRequest {
                caller,
                key: key.clone(),
                expected_catalog_revision: state(&registry.connection)?.revision,
                operation,
            };
            Ok((key, apply(registry, &request)?))
        };
        seed_group(&registry, project())?;
        let first = rename(project(), 1, "Renamed 0")?;
        let (first_key, _) = mutate(&mut registry, 0, first.clone())?;
        let mut last = None;
        for n in 1..=1100u128 {
            let revision: i64 = registry.connection.query_row(
                "SELECT definition_revision FROM query_projects WHERE id=?1",
                [project().to_string()],
                |row| row.get(0),
            )?;
            last = Some(mutate(
                &mut registry,
                n,
                CatalogOperation::RenameProject {
                    id: project(),
                    expected_definition_revision: CatalogRevision::try_from(u64::try_from(
                        revision,
                    )?)?,
                    name: format!("Renamed {n}"),
                },
            )?);
            let count: i64 = registry.connection.query_row(
                "SELECT count(*) FROM index_operation_receipts",
                [],
                |row| row.get(0),
            )?;
            assert!(count < 1024, "receipt count {count} after mutation {n}");
        }
        for id in [&completion, &foreign] {
            let kept: bool = registry.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM index_operation_receipts WHERE id=?1)",
                [id],
                |row| row.get(0),
            )?;
            assert!(kept, "unfinished receipt {id} was pruned");
        }
        // The newest receipt stays answerable to its own retry.
        let (last_key, last_receipt) = last.unwrap();
        assert_eq!(
            registry.catalog_receipt(caller, &last_key)?,
            Some(last_receipt)
        );
        // The first receipt was pruned and its epoch rotated away: the key
        // expires explicitly, and replaying it changes nothing.
        assert!(first_key.epoch < registry.saved_request_epoch()?.1);
        assert!(registry.catalog_receipt(caller, &first_key).is_err());
        let replay = CatalogRequest {
            caller,
            key: first_key,
            expected_catalog_revision: state(&registry.connection)?.revision,
            operation: first,
        };
        let before = state(&registry.connection)?;
        assert!(registry.catalog_preview(&replay).is_err());
        assert_eq!(state(&registry.connection)?, before);
        Ok(())
    }
    #[test]
    fn source_pages_are_index_scoped_and_reject_records_larger_than_budget() -> Result<()> {
        let (_root, mut registry) = setup()?;
        let (index, source) = seed_index(&registry, 20)?;
        seed_index(&registry, 22)?;
        let request = CatalogPageRequest {
            kind: CatalogKind::Sources,
            index_id: Some(index),
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: 32,
            max_bytes: 1024,
        };
        let page = registry.catalog_page(&request)?;
        assert_eq!(page.items.len(), 1);
        assert!(page.continuation.is_none());
        let CatalogItem::Source(row) = &page.items[0] else {
            panic!()
        };
        assert_eq!(row.id, source);
        assert_eq!(row.index_id, index);
        // The immutable-root trigger intentionally protects existing identities.
        // A new fixture may carry a large original path, without opening that path.
        let huge = SourceRootId::from_identity(Incarnation::from_bytes([80; 16]));
        registry.connection.execute(
            "INSERT INTO index_sources VALUES(?1,?2,?3,0,1)",
            params![
                huge.to_string(),
                index.to_string(),
                format!("/{}", "x".repeat(2000))
            ],
        )?;
        let first = registry.catalog_page(&request)?;
        assert!(first.continuation.is_some());
        let next = CatalogPageRequest {
            after: first.continuation,
            expected_catalog_revision: Some(first.revision),
            ..request
        };
        assert!(registry.catalog_page(&next).is_err());
        Ok(())
    }
    fn seed_index(registry: &ServiceRegistry, n: u8) -> Result<(IndexId, SourceRootId)> {
        let index = IndexId::from_identity(Incarnation::from_bytes([n; 16]));
        let source = SourceRootId::from_identity(Incarnation::from_bytes([n + 1; 16]));
        let backing = ProjectRegistration::new(
            format!("/fixture/{n}"),
            format!("/fixture/data/{n}"),
            format!("index{n}"),
        )?;
        registry.connection.execute("INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4',?5,'Fixture',1,1,0,NULL,0,'complete')",params![index.to_string(),backing.binding.to_string(),backing.root,backing.data_root,backing.collection])?;
        registry.connection.execute(
            "INSERT INTO index_sources VALUES(?1,?2,?3,1,1)",
            params![
                source.to_string(),
                index.to_string(),
                format!("/fixture/{n}")
            ],
        )?;
        Ok((index, source))
    }
    #[test]
    fn preexisting_duplicate_index_names_remain_readable_in_id_order() -> Result<()> {
        let (_temp, mut registry) = setup()?;
        let (second, _) = seed_index(&registry, 2)?;
        let (first, _) = seed_index(&registry, 1)?;
        registry.connection.execute(
            "UPDATE index_definitions SET name='FIXTURE' WHERE id=?1",
            [second.to_string()],
        )?;
        let page = registry.catalog_page(&CatalogPageRequest {
            kind: CatalogKind::Indexes,
            index_id: None,
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: 2,
            max_bytes: MAX_PAGE_BYTES,
        })?;
        assert!(page.continuation.is_none());
        assert_eq!(page.items.len(), 2);
        for (item, (id, name)) in page
            .items
            .into_iter()
            .zip([(first, "Fixture"), (second, "FIXTURE")])
        {
            let CatalogItem::Index(index) = &item else {
                anyhow::bail!("expected an index definition");
            };
            assert_eq!(index.id, id);
            assert_eq!(index.name, name);
            assert!(!index.tombstone);
            let detail =
                registry.catalog_detail(&CatalogEntity::Index { id }, Some(page.revision))?;
            assert_eq!(detail.item, Some(item));
        }

        let (other, _) = seed_index(&registry, 3)?;
        let rename = request(
            &registry,
            43,
            CatalogOperation::RenameIndex {
                id: other,
                expected_definition_revision: CatalogRevision::INITIAL,
                name: "fixture".into(),
            },
        )?;
        let refusal = registry.catalog_preview(&rename).unwrap_err();
        assert_eq!(
            refusal.downcast_ref::<super::super::IndexNameConflict>(),
            Some(&super::super::IndexNameConflict { index_id: first }),
        );
        Ok(())
    }

    #[test]
    fn rename_refuses_a_live_names_owner_and_allows_case_only_edits() -> Result<()> {
        let (_temp, mut registry) = setup()?;
        let (first, _) = seed_index(&registry, 1)?;
        let (second, _) = seed_index(&registry, 2)?;
        registry.connection.execute(
            "UPDATE index_definitions SET name='Other' WHERE id=?1",
            [second.to_string()],
        )?;
        let operation = CatalogOperation::RenameIndex {
            id: second,
            expected_definition_revision: CatalogRevision::INITIAL,
            name: "FIXTURE".into(),
        };
        let request = request(&registry, 42, operation)?;
        let rejected = registry.catalog_preview(&request).unwrap_err();
        assert_eq!(
            rejected.downcast_ref::<super::super::IndexNameConflict>(),
            Some(&super::super::IndexNameConflict { index_id: first }),
        );
        let rejected = registry
            .catalog_apply(&request, Sha256Digest::from_bytes([0; 32]))
            .unwrap_err();
        assert_eq!(
            rejected.downcast_ref::<super::super::IndexNameConflict>(),
            Some(&super::super::IndexNameConflict { index_id: first }),
        );
        assert_eq!(index_record(&registry.connection, second)?.name, "Other");
        assert!(
            registry
                .catalog_receipt(request.caller, &request.key)?
                .is_none()
        );

        let mut case_only = request.clone();
        case_only.operation = CatalogOperation::RenameIndex {
            id: first,
            expected_definition_revision: CatalogRevision::INITIAL,
            name: "FIXTURE".into(),
        };
        apply(&mut registry, &case_only)?;
        assert_eq!(index_record(&registry.connection, first)?.name, "FIXTURE");
        Ok(())
    }

    #[test]
    fn deleting_project_preserves_shared_and_independent_context_defaults() -> Result<()> {
        let (_root, mut registry) = setup()?;
        let p1 = project();
        let p2 = QueryProjectId::from_identity(Incarnation::from_bytes([9; 16]));
        for p in [p1, p2] {
            registry.connection.execute(
                "INSERT INTO query_projects VALUES(?1,'Fixture',1,1,1)",
                [p.to_string()],
            )?;
        }
        let folders = [
            seed_index(&registry, 20)?,
            seed_index(&registry, 22)?,
            seed_index(&registry, 24)?,
        ];
        for (group, folder) in [
            (p1, folders[0]),
            (p1, folders[1]),
            (p2, folders[0]),
            (p2, folders[2]),
        ] {
            whole_root(&registry, group, folder)?;
        }
        let [(shared, _), (gone, _), (independent, _)] = folders;
        let context = ContextChoices {
            id: ContextId::from_identity(Incarnation::from_bytes([30; 16])),
            host: Sha256Digest::from_bytes([31; 32]),
            key: Sha256Digest::from_bytes([32; 32]),
            kind: ContextKind::Workspace,
            name: "Two Projects".into(),
            revision: CatalogRevision::INITIAL,
            project_ids: vec![p1, p2],
            index_ids: vec![shared, gone, independent],
        };
        let r = request(
            &registry,
            33,
            CatalogOperation::SetContext {
                context: context.clone(),
                expected_revision: None,
            },
        )?;
        apply(&mut registry, &r)?;
        let r = request(
            &registry,
            34,
            CatalogOperation::DeleteProject {
                id: p1,
                expected_definition_revision: CatalogRevision::INITIAL,
                expected_scope_revision: CatalogRevision::INITIAL,
                expected_defaults_revision: CatalogRevision::INITIAL,
            },
        )?;
        apply(&mut registry, &r)?;
        let CatalogItem::Context(saved) = item(
            &registry.connection,
            CatalogKind::Contexts,
            &context.id.to_string(),
        )?
        else {
            panic!()
        };
        assert_eq!(saved.project_ids, vec![p2]);
        assert_eq!(saved.index_ids, vec![shared, independent]);
        assert_eq!(saved.revision, CatalogRevision::INITIAL.next()?);
        assert_eq!(
            registry
                .connection
                .query_row("SELECT count(*) FROM index_definitions", [], |r| r
                    .get::<_, i64>(0))?,
            3
        );
        assert_eq!(
            registry
                .connection
                .query_row("SELECT count(*) FROM index_sources", [], |r| r
                    .get::<_, i64>(0))?,
            3
        );
        Ok(())
    }
    fn setup() -> Result<(tempfile::TempDir, ServiceRegistry)> {
        let root = tempfile::tempdir()?;
        let registry = ServiceRegistry::open(root.path(), Incarnation::from_bytes([1; 16]))?;
        super::super::fixture::admit(&registry.connection, true, 0)?;
        Ok((root, registry))
    }
    /// A group row without rules; only a native change reviews a directory.
    fn seed_group(registry: &ServiceRegistry, id: QueryProjectId) -> Result<()> {
        registry.connection.execute(
            "INSERT INTO query_projects VALUES(?1,'Reviewed',1,1,1)",
            [id.to_string()],
        )?;
        Ok(())
    }
    fn whole_root(
        registry: &ServiceRegistry,
        group: QueryProjectId,
        (index_id, source_root_id): (IndexId, SourceRootId),
    ) -> Result<()> {
        super::super::fixture::rule(
            &registry.connection,
            group,
            &airk_core::location_selection::Location {
                index_id,
                source_root_id,
                path: String::new(),
            },
            airk_core::group_rules::RuleMode::Subtree,
        )
    }
    fn rename(id: QueryProjectId, revision: u64, name: &str) -> Result<CatalogOperation> {
        Ok(CatalogOperation::RenameProject {
            id,
            expected_definition_revision: CatalogRevision::try_from(revision)?,
            name: name.into(),
        })
    }
    fn request(
        registry: &ServiceRegistry,
        nonce: u8,
        operation: CatalogOperation,
    ) -> Result<CatalogRequest> {
        let (namespace, epoch): (String, i64) = registry.connection.query_row(
            "SELECT incarnation,request_epoch FROM service_meta WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let namespace = namespace.parse()?;
        let epoch = u64::try_from(epoch)?;
        Ok(CatalogRequest {
            caller: Incarnation::from_bytes([5; 16]),
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([nonce; 16]),
            },
            expected_catalog_revision: state(&registry.connection)?.revision,
            operation,
        })
    }
    fn project() -> QueryProjectId {
        QueryProjectId::from_identity(Incarnation::from_bytes([6; 16]))
    }
    fn apply(registry: &mut ServiceRegistry, request: &CatalogRequest) -> Result<CatalogReceipt> {
        let preview = registry.catalog_preview(request)?;
        registry.catalog_apply(request, preview.identity()?)
    }
    #[test]
    fn preview_rolls_back_write_barrier_and_apply_replays_after_delete_and_epoch_change()
    -> Result<()> {
        let (_root, mut registry) = setup()?;
        seed_group(&registry, project())?;
        let change = request(&registry, 7, rename(project(), 1, "Renamed")?)?;
        let original = state(&registry.connection)?;
        let preview = registry.catalog_preview(&change)?;
        let names = |items: &[CatalogItem]| -> Vec<String> {
            items
                .iter()
                .map(|item| match item {
                    CatalogItem::Project(group) => group.name.clone(),
                    _ => panic!("expected a group"),
                })
                .collect()
        };
        assert_eq!(names(&preview.before), ["Reviewed"]);
        assert_eq!(names(&preview.after), ["Renamed"]);
        assert_eq!(state(&registry.connection)?, original);
        assert_eq!(
            project_record(&registry.connection, &project().to_string())?.name,
            "Reviewed"
        );
        let receipt = registry.catalog_apply(&change, preview.identity()?)?;
        let delete = request(
            &registry,
            8,
            CatalogOperation::DeleteProject {
                id: project(),
                expected_definition_revision: CatalogRevision::INITIAL.next()?,
                expected_scope_revision: CatalogRevision::INITIAL,
                expected_defaults_revision: CatalogRevision::INITIAL,
            },
        )?;
        assert!(apply(&mut registry, &delete)?.authority_fence_required);
        registry.connection.execute(
            "UPDATE service_meta SET request_epoch=request_epoch+1 WHERE id=1",
            [],
        )?;
        assert_eq!(
            registry.catalog_receipt(change.caller, &change.key)?,
            Some(receipt.clone())
        );
        assert_eq!(
            registry.catalog_apply(&change, preview.identity()?)?,
            receipt
        );
        assert!(
            optional_item(
                &registry.connection,
                CatalogKind::Projects,
                &project().to_string()
            )?
            .is_empty()
        );
        let mut different = change.clone();
        different.operation = rename(project(), 1, "Changed")?;
        assert!(
            registry
                .catalog_apply(&different, preview.identity()?)
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn stale_preview_and_definition_fences_leave_metadata_and_receipts_unchanged() -> Result<()> {
        let (_root, mut registry) = setup()?;
        seed_group(&registry, project())?;
        let rename = request(&registry, 8, rename(project(), 1, "Renamed")?)?;
        let preview = registry.catalog_preview(&rename)?;
        assert!(
            registry
                .catalog_apply(&rename, Sha256Digest::from_bytes([0; 32]))
                .is_err()
        );
        assert!(
            registry
                .catalog_receipt(rename.caller, &rename.key)?
                .is_none()
        );
        apply(&mut registry, &rename)?;
        assert!(registry.catalog_apply(&rename, preview.identity()?).is_ok());
        let stale = request(
            &registry,
            9,
            CatalogOperation::RenameProject {
                id: project(),
                expected_definition_revision: CatalogRevision::INITIAL,
                name: "Stale".into(),
            },
        )?;
        let before = state(&registry.connection)?;
        assert!(registry.catalog_preview(&stale).is_err());
        assert_eq!(state(&registry.connection)?, before);
        let CatalogItem::Project(p) = item(
            &registry.connection,
            CatalogKind::Projects,
            &project().to_string(),
        )?
        else {
            panic!()
        };
        assert_eq!(p.name, "Renamed");
        assert_eq!(p.scope_revision, CatalogRevision::INITIAL);
        assert_eq!(p.defaults_revision, CatalogRevision::INITIAL);
        Ok(())
    }
    #[test]
    fn catalog_pages_are_bounded_and_continuations_bind_revision_and_kind() -> Result<()> {
        let (_root, mut registry) = setup()?;
        for n in 10..13 {
            seed_group(
                &registry,
                QueryProjectId::from_identity(Incarnation::from_bytes([n; 16])),
            )?;
        }
        let first = CatalogPageRequest {
            kind: CatalogKind::Projects,
            index_id: None,
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: 1,
            max_bytes: 1024,
        };
        let page = registry.catalog_page(&first)?;
        assert_eq!(page.items.len(), 1);
        assert!(page.continuation.is_some());
        let next = CatalogPageRequest {
            after: page.continuation,
            expected_catalog_revision: Some(page.revision),
            ..first
        };
        let page2 = registry.catalog_page(&next)?;
        assert_ne!(page.items, page2.items);
        let mut forged = next.clone();
        forged.kind = CatalogKind::Indexes;
        assert!(registry.catalog_page(&forged).is_err());
        let r = request(
            &registry,
            14,
            rename(
                QueryProjectId::from_identity(Incarnation::from_bytes([10; 16])),
                1,
                "Later",
            )?,
        )?;
        apply(&mut registry, &r)?;
        assert!(
            registry
                .catalog_page(&next)
                .unwrap_err()
                .is::<CatalogRevisionChanged>()
        );
        Ok(())
    }
}

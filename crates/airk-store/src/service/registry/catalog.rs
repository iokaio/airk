// SPDX-License-Identifier: Apache-2.0
//! The one registry layout and its bounded catalog metadata. A registry is
//! created whole at schema 15 and is never migrated.
use super::ServiceRegistry;
use airk_core::{
    catalog_fences::MAX_FENCE_BYTES,
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{CatalogRevision, IndexId},
    service::ProjectBinding,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const SCHEMA: &str = include_str!("../../service_catalog_schema.sql");
const MAX_SCHEMA_OBJECTS: usize = 512;
const MAX_SCHEMA_BYTES: usize = 512 * 1024;
const MAX_OBJECT_SQL: usize = 16384;
pub const SUPPORTED_AUTHORITY_CONTRACT: u32 = 1;
pub const SUPPORTED_POLICY_CONTRACT: u32 = 1;

/// A live catalog definition already owns the requested display name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexNameConflict {
    pub index_id: IndexId,
}

impl IndexNameConflict {
    pub const CODE: &str = "index_name_conflict";
}

impl std::fmt::Display for IndexNameConflict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "index name is already used by {}", self.index_id)
    }
}

impl std::error::Error for IndexNameConflict {}

/// Why the retained index of a folder cannot be purged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexPurgeRefused {
    NotRemoved,
    Pending,
    AlreadyPurged,
}

impl IndexPurgeRefused {
    pub const fn code(self) -> &'static str {
        match self {
            Self::NotRemoved => "index_not_removed",
            Self::Pending => "index_purge_pending",
            Self::AlreadyPurged => "index_already_purged",
        }
    }
}

impl std::fmt::Display for IndexPurgeRefused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.code())
    }
}

impl std::error::Error for IndexPurgeRefused {}

fn require_index_name_available(
    db: &Connection,
    name: &str,
    except_index: Option<IndexId>,
    except_binding: Option<ProjectBinding>,
) -> Result<()> {
    let name = name.to_lowercase();
    let mut query = db.prepare(
        "SELECT id,name FROM index_definitions WHERE tombstone=0
         AND (?1 IS NULL OR id<>?1) AND (?2 IS NULL OR legacy_binding<>?2) ORDER BY id",
    )?;
    let mut rows = query.query(params![
        except_index.map(|id| id.to_string()),
        except_binding.map(|binding| binding.to_string()),
    ])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>(1)?.to_lowercase() == name {
            anyhow::bail!(IndexNameConflict {
                index_id: row.get::<_, String>(0)?.parse()?,
            });
        }
    }
    Ok(())
}

/// The registry of another AIRK format. It was not opened any further and its
/// bytes are unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistrySchemaUnsupported {
    pub found: i64,
}
impl RegistrySchemaUnsupported {
    pub const CODE: &str = "service_registry_schema_unsupported";
}
impl std::fmt::Display for RegistrySchemaUnsupported {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}: this library uses registry schema {}, and this AIRK reads only schema {}. It was left unchanged. Uninstall AIRK and choose Remove everything, then install it again and add your folders",
            Self::CODE,
            self.found,
            airk_core::index_catalog::REGISTRY_SCHEMA
        )
    }
}
impl std::error::Error for RegistrySchemaUnsupported {}

/// The first check of every open, before any table is read.
pub(super) fn require_schema(connection: &Connection) -> Result<()> {
    let application: i64 =
        connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    ensure!(
        application == super::APPLICATION,
        "unsupported service registry format"
    );
    let found: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    ensure!(
        found == i64::from(airk_core::index_catalog::REGISTRY_SCHEMA),
        RegistrySchemaUnsupported { found }
    );
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct AdmissionPending;
impl std::fmt::Display for AdmissionPending {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("index catalog upgrade is pending; resume owned installation")
    }
}
impl std::error::Error for AdmissionPending {}

pub fn capabilities() -> airk_core::index_catalog::CatalogCapabilities {
    airk_core::index_catalog::CatalogCapabilities {
        maximum_registry_schema: airk_core::index_catalog::REGISTRY_SCHEMA,
        authority_contract: SUPPORTED_AUTHORITY_CONTRACT,
        policy_contract: SUPPORTED_POLICY_CONTRACT,
        reference_refresh_contract: Some(1),
        // Wire field: catalog activation is always available to this runtime.
        production_activation_enabled: true,
    }
}

pub mod upgrade;

pub mod genesis;

pub mod setup;

pub mod source_change;

pub mod policy;

mod availability;
pub(super) mod containment;
mod descriptions;
#[cfg(test)]
pub(super) mod fixture;
mod groups;
pub mod look;
pub mod remembered;
mod root_witness;
pub use operations::GroupExclusionProbe;
pub use root_witness::{RootLook, exclusion_roots_digest, look_at};

/// Save the rules of a fixture group through the product writer, outside a
/// catalog request.
#[cfg(any(test, feature = "test-support"))]
pub fn save_group_rules(
    db: &Connection,
    group: airk_core::index_catalog::QueryProjectId,
    rules: &[airk_core::group_rules::GroupRuleDraft],
) -> Result<()> {
    groups::replace(db, group, rules)
}

/// Let agents read a whole fixture folder that has no availability record,
/// through the product writer, outside a catalog request.
#[cfg(any(test, feature = "test-support"))]
pub fn save_agent_access(db: &Connection, index: airk_core::index_catalog::IndexId) -> Result<()> {
    availability::set(db, index, None, true, &[], look::Disk::Now)
}

pub mod operations;

mod binding_lookup;

mod retirement_evidence;
pub use retirement_evidence::NativeIndexRetirementEvidence;
// Bounded operation records (record cleanups of 23 November 2026, items 1-3).
pub(super) mod record_pruning;

pub(crate) mod wal;

pub(super) mod registry_rows;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SchemaObject {
    kind: String,
    name: String,
    table: String,
    sql: String,
}

fn schema_objects(connection: &Connection) -> Result<Vec<SchemaObject>> {
    fn text(row: &rusqlite::Row<'_>, column: usize, maximum: usize) -> Result<String> {
        let bytes: Vec<u8> = row.get(column)?;
        ensure!(
            bytes.len() <= maximum,
            "registry schema field exceeds byte bound"
        );
        Ok(String::from_utf8(bytes)?)
    }
    // BLOB substr bounds UTF-8 bytes before allocating Rust strings, including
    // names from a corrupt/foreign schema. Character-count limits are insufficient.
    let mut statement=connection.prepare("SELECT substr(CAST(type AS BLOB),1,33),substr(CAST(name AS BLOB),1,257),substr(CAST(tbl_name AS BLOB),1,257),coalesce(substr(CAST(sql AS BLOB),1,16385),X'') FROM sqlite_schema ORDER BY type,name LIMIT 513")?;
    let mut rows = statement.query([])?;
    let mut objects = Vec::new();
    let mut bytes = 0usize;
    while let Some(row) = rows.next()? {
        let object = SchemaObject {
            kind: text(row, 0, 32)?,
            name: text(row, 1, 256)?,
            table: text(row, 2, 256)?,
            sql: text(row, 3, MAX_OBJECT_SQL)?.replace("\r\n", "\n"),
        };
        bytes = bytes
            .checked_add(
                object.sql.len() + object.name.len() + object.table.len() + object.kind.len(),
            )
            .context("registry schema size overflow")?;
        ensure!(
            objects.len() < MAX_SCHEMA_OBJECTS
                && object.sql.len() <= MAX_OBJECT_SQL
                && bytes <= MAX_SCHEMA_BYTES,
            "registry schema exceeds bounded format"
        );
        objects.push(object);
    }
    Ok(objects)
}

/// All interpolated names/conditions below are compiled constants, never input.
fn capacity_triggers(connection: &Connection) -> Result<()> {
    for table in [
        "index_definitions",
        "query_projects",
        "index_contexts",
        "index_operation_receipts",
    ] {
        connection.execute_batch(&format!("CREATE TRIGGER {table}_capacity BEFORE INSERT ON {table} WHEN (SELECT count(*) FROM {table})>=1024 BEGIN SELECT RAISE(ABORT,'index catalog capacity exceeded'); END;"))?;
    }
    for (table, condition, maximum) in [
        ("index_sources", "index_id=NEW.index_id", 17),
        ("index_source_aliases", "source_id=NEW.source_id", 16),
        ("group_rules", "project_id=NEW.project_id", 128),
        ("project_default_indexes", "project_id=NEW.project_id", 32),
        ("agent_availability_roots", "index_id=NEW.index_id", 17),
        (
            "agent_availability_exclusions",
            "index_id=NEW.index_id",
            128,
        ),
        // Every spelling of every exclusion, once for each holder.
        ("agent_availability_retired", "index_id=NEW.index_id", 1024),
        ("context_projects", "context_id=NEW.context_id", 32),
        ("context_default_indexes", "context_id=NEW.context_id", 32),
    ] {
        connection.execute_batch(&format!("CREATE TRIGGER {table}_capacity BEFORE INSERT ON {table} WHEN (SELECT count(*) FROM {table} WHERE {condition})>={maximum} BEGIN SELECT RAISE(ABORT,'index catalog group capacity exceeded'); END;"))?;
    }
    Ok(())
}

fn write_barriers(connection: &Connection) -> Result<()> {
    let tables = schema_objects(connection)?
        .into_iter()
        .filter(|object| {
            object.kind == "table"
                && object.name != "index_catalog_meta"
                && !object.name.starts_with("sqlite_")
        })
        .map(|object| object.name)
        .collect::<Vec<_>>();
    for table in tables {
        // Compiled expected schema names only. Do not turn an arbitrary table
        // discovered in a foreign database into executable SQL.
        ensure!(
            table.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "invalid compiled registry table name"
        );
        for action in ["INSERT", "UPDATE", "DELETE"] {
            let suffix = action.to_ascii_lowercase();
            connection.execute_batch(&format!("CREATE TRIGGER catalog_write_{table}_{suffix} AFTER {action} ON {table} WHEN EXISTS(SELECT 1 FROM index_catalog_meta WHERE id=1 AND activated=1 AND accepted_new_writes=0) BEGIN UPDATE index_catalog_meta SET accepted_new_writes=1 WHERE id=1; END;"))?;
        }
    }
    Ok(())
}

/// The complete layout, in the caller's transaction. The same statements build
/// the layout that every open compares with, so there is no second roster.
pub(super) fn create_schema(connection: &Connection) -> Result<()> {
    connection.execute_batch(SCHEMA)?;
    capacity_triggers(connection)?;
    write_barriers(connection)
}

fn expected() -> Result<&'static Vec<SchemaObject>> {
    static LAYOUT: OnceLock<Result<Vec<SchemaObject>, String>> = OnceLock::new();
    LAYOUT
        .get_or_init(|| {
            (|| -> Result<_> {
                let connection = Connection::open_in_memory()?;
                create_schema(&connection)?;
                schema_objects(&connection)
            })()
            .map_err(|error| format!("{error:#}"))
        })
        .as_ref()
        .map_err(|error| anyhow::anyhow!("compiled registry schema is invalid: {error}"))
}

/// Compiled table names only.
fn tables() -> Result<impl Iterator<Item = &'static str>> {
    Ok(expected()?
        .iter()
        .filter(|object| object.kind == "table" && !object.name.starts_with("sqlite_"))
        .map(|object| object.name.as_str()))
}

fn markers(connection: &Connection) -> Result<(i64, i64)> {
    Ok(connection.query_row(
        "SELECT authority_contract,policy_contract FROM index_catalog_meta WHERE id=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

/// The SQL column for the body of a stored receipt. It reads one byte more than
/// the largest one may have, so that a longer one is noticed.
fn receipt_body() -> String {
    format!("substr(payload,1,{})", MAX_FENCE_BYTES + 1)
}

/// A receipt that was read whole and is within the bound of every receipt.
/// `length` is the stored one.
fn is_whole_receipt(length: i64, body: &[u8]) -> bool {
    body.len() <= MAX_FENCE_BYTES
        && usize::try_from(length).is_ok_and(|length| length == body.len())
}

/// Whether the registry has been admitted as an index catalog. Every registry
/// has the catalog tables; only admission writes the metadata row.
pub(super) fn admitted(connection: &Connection) -> Result<bool> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM index_catalog_meta WHERE id=1)",
        [],
        |row| row.get(0),
    )?)
}

/// The first policy write records its contract in the same transaction.
pub(super) fn record_policy_contract(connection: &Connection) -> Result<()> {
    ensure!(
        !connection.is_autocommit() && markers(connection)?.0 == 1,
        "policy installation requires qualified authority 1 and a transaction"
    );
    connection.execute(
        "UPDATE index_catalog_meta SET policy_contract=1,accepted_new_writes=1 WHERE id=1",
        [],
    )?;
    Ok(())
}

/// Match the entire physical layout before trusting any row.
pub(super) fn validate_shape(connection: &Connection) -> Result<()> {
    ensure!(
        schema_objects(connection)? == *expected()?,
        "unsupported registry table, index, foreign-key or trigger shape"
    );
    Ok(())
}

pub(super) fn schema_digest(connection: &Connection) -> Result<Sha256Digest> {
    objects_digest(&schema_objects(connection)?)
}

fn objects_digest(objects: &[SchemaObject]) -> Result<Sha256Digest> {
    Ok(framed_digest(
        b"airk/registry-ddl/1",
        &[&serde_json::to_vec(objects)?],
    ))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogState {
    pub schema: u32,
    pub namespace: Incarnation,
    pub revision: CatalogRevision,
    pub activated: bool,
    pub accepted_new_writes: bool,
    pub authority_contract: u32,
    pub policy_contract: u32,
    pub upgrade_id: Incarnation,
    pub schema_digest: Sha256Digest,
    pub origin_digest: Sha256Digest,
}

pub(super) fn state(connection: &Connection) -> Result<CatalogState> {
    let namespace: String = connection.query_row(
        "SELECT incarnation FROM service_meta WHERE id=1",
        [],
        |row| row.get(0),
    )?;
    let raw=connection.query_row("SELECT revision,activated,accepted_new_writes,authority_contract,policy_contract,upgrade_id,schema_digest,origin_digest FROM index_catalog_meta WHERE id=1",[],|row| Ok((row.get::<_,i64>(0)?,row.get::<_,i64>(1)?,row.get::<_,i64>(2)?,row.get::<_,u32>(3)?,row.get::<_,u32>(4)?,row.get::<_,String>(5)?,row.get::<_,String>(6)?,row.get::<_,String>(7)?))).optional()?.context("catalog admission metadata missing")?;
    ensure!(
        matches!(raw.1, 0 | 1) && matches!(raw.2, 0 | 1) && (raw.2 == 0 || raw.1 == 1),
        "invalid catalog activation or write barrier"
    );
    let schema_digest: Sha256Digest = raw.6.parse()?;
    ensure!(
        schema_digest == objects_digest(expected()?)?,
        "catalog schema identity is unsupported"
    );
    ensure!(raw.4 <= raw.3, "invalid source-policy contract");
    super::runtime_contract::RequiredCapabilities {
        minimum_registry_schema: airk_core::index_catalog::REGISTRY_SCHEMA,
        authority_contract: raw.3,
        policy_contract: raw.4,
    }
    .require_supported(&capabilities())
    .context("unsupported index authority or source-policy contract")?;
    Ok(CatalogState {
        schema: connection.pragma_query_value(None, "user_version", |row| row.get(0))?,
        namespace: namespace.parse()?,
        revision: u64::try_from(raw.0)?.try_into()?,
        activated: raw.1 == 1,
        accepted_new_writes: raw.2 == 1,
        authority_contract: raw.3,
        policy_contract: raw.4,
        upgrade_id: raw.5.parse()?,
        schema_digest,
        origin_digest: raw.7.parse()?,
    })
}

/// The exact format of an open registry, whether or not it holds a catalog.
pub(super) fn validate_format(connection: &Connection) -> Result<()> {
    require_schema(connection)?;
    let pages: i64 = connection.pragma_query_value(None, "page_count", |row| row.get(0))?;
    let size: i64 = connection.pragma_query_value(None, "page_size", |row| row.get(0))?;
    ensure!(
        size == 4096 && pages > 0 && pages <= (super::MAX_DATABASE_BYTES / 4096) as i64,
        "index catalog exceeds registry bound"
    );
    validate_shape(connection)
}

/// An admitted catalog in its exact format.
pub(super) fn validate_existing(connection: &Connection) -> Result<()> {
    validate_format(connection)?;
    state(connection)?;
    Ok(())
}

impl ServiceRegistry {
    /// Administrative metadata only. Does not activate, import, grant or index.
    pub fn catalog_state(&self) -> Result<Option<CatalogState>> {
        if !admitted(&self.connection)? {
            return Ok(None);
        }
        validate_existing(&self.connection)?;
        Ok(Some(state(&self.connection)?))
    }
}

#[cfg(test)]
mod tests;

fn pending_folder_fence(db: &Connection, index: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM index_operation_receipts
         WHERE kind='catalog_management_fenced' AND stage<>'metadata_applied'
           AND json_extract(payload,'$.request.operation.id')=?1
           AND json_extract(payload,'$.request.operation.operation')
               IN ('change_index_policy','begin_index_source_change','retire_index','set_agent_availability'))",
        [index],
        |row| row.get(0),
    )?)
}

/// Registry authority for recovering an existing selection, with the catalog
/// stable under the caller's write transaction and the project lease held.
pub(super) fn repair_selection_sources(
    db: &Connection,
    project: airk_core::service::ProjectBinding,
) -> Result<(
    Vec<airk_core::source_policy::SourceRoot>,
    Option<airk_core::catalog_policy::PolicySnapshot>,
)> {
    use crate::service::collection::SelectionSettingsUnverified;
    let state = operations::ready(db)?;
    ensure!(
        state.authority_contract == 1 && state.policy_contract <= SUPPORTED_POLICY_CONTRACT,
        SelectionSettingsUnverified("source folders")
    );
    let id: Option<String> = db.query_row(
        "SELECT i.id FROM index_definitions i JOIN projects p ON p.binding=i.active_registration
         WHERE i.legacy_binding=?1 AND i.active_registration=?1 AND p.registered=1
           AND i.tombstone=0 AND i.source_import_state='complete'",
        [project.to_string()], |row| row.get(0),
    ).optional()?;
    let id = id.ok_or(SelectionSettingsUnverified("source folders"))?;
    let pending = pending_folder_fence(db, &id)?;
    ensure!(
        !pending,
        SelectionSettingsUnverified("waiting folder change")
    );
    let id = id.parse()?;
    let roots = policy::source_roots(db, id)?;
    let policy = policy::snapshot(db, id)?;
    ensure!(
        policy
            .as_ref()
            .is_none_or(|snapshot| snapshot.policy.roots == roots),
        SelectionSettingsUnverified("source folders")
    );
    Ok((roots, policy))
}

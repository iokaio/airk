// SPDX-License-Identifier: Apache-2.0
//! Test rows only. They claim no native admission and no reviewed directory.
use super::*;
use airk_core::{
    catalog_management::{CatalogOperation, CatalogReceipt, CatalogRequest},
    group_rules::{RuleId, RuleMode},
    index_catalog::SourceRootId,
    location_selection::Location,
    service::{ProjectRegistration, RequestKey},
};

/// The metadata row that native admission writes, at revision 1.
pub(in crate::service::registry) fn admit(
    db: &Connection,
    activated: bool,
    authority: u32,
) -> Result<()> {
    db.execute(
        "INSERT INTO index_catalog_meta VALUES(1,1,?1,0,?2,0,?3,?4,?5)",
        params![
            activated,
            authority,
            Incarnation::from_bytes([2; 16]).to_string(),
            schema_digest(db)?.to_string(),
            Sha256Digest::from_bytes([3; 32]).to_string()
        ],
    )?;
    validate_existing(db)
}

/// One saved rule whose reviewed root is the digest of zeros.
pub(in crate::service::registry) fn rule(
    db: &Connection,
    group: airk_core::index_catalog::QueryProjectId,
    at: &Location,
    mode: RuleMode,
) -> Result<()> {
    db.execute(
        "INSERT INTO group_rules VALUES(?1,?2,?3,?4,?5,?6,?7,NULL)",
        params![
            group.to_string(),
            RuleId::group(group, at, mode).to_string(),
            at.index_id.to_string(),
            at.source_root_id.to_string(),
            mode.as_str(),
            at.path,
            "0".repeat(64)
        ],
    )?;
    Ok(())
}

/// One registered folder with a single source root at a real directory.
pub(super) struct Folder {
    pub index: IndexId,
    pub source: SourceRootId,
    pub binding: ProjectBinding,
    pub root: std::path::PathBuf,
}

impl Folder {
    pub fn at(&self, path: &str) -> Location {
        Location {
            index_id: self.index,
            source_root_id: self.source,
            path: path.into(),
        }
    }
}

/// A catalog whose folders are the given real directories below one new root.
/// It admits metadata changes only, so edits apply without a native fence.
pub(super) fn library<const N: usize>(
    roots: [&str; N],
) -> Result<(tempfile::TempDir, ServiceRegistry, [Folder; N])> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    std::fs::create_dir(base.join("control"))?;
    let mut registry =
        ServiceRegistry::open(&base.join("control"), Incarnation::from_bytes([1; 16]))?;
    admit(&registry.connection, true, 0)?;
    let mut folders = Vec::new();
    for (root, n) in roots.into_iter().zip(1_u8..) {
        folders.push(add(&mut registry, &base, root, n)?);
    }
    let folders = folders
        .try_into()
        .ok()
        .context("one folder for each root")?;
    Ok((temp, registry, folders))
}

pub(super) fn add(
    registry: &mut ServiceRegistry,
    base: &std::path::Path,
    root: &str,
    n: u8,
) -> Result<Folder> {
    let path = base.join(root);
    std::fs::create_dir_all(&path)?;
    let registration = ProjectRegistration::new(
        path.to_str().context("fixture path")?.into(),
        base.join(format!("data-{n}"))
            .to_str()
            .context("fixture path")?
            .into(),
        format!("folder-{n}"),
    )?;
    registry.register(&registration)?;
    let folder = Folder {
        index: IndexId::from_identity(Incarnation::from_bytes([n; 16])),
        source: SourceRootId::from_identity(Incarnation::from_bytes([100 + n; 16])),
        binding: registration.binding,
        root: path,
    };
    registry.connection.execute("INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,?6,1,1,0,NULL,0,'complete')",params![folder.index.to_string(),registration.binding.to_string(),registration.root,registration.data_root,registration.collection,format!("Folder {n}")])?;
    registry.connection.execute(
        "INSERT INTO index_sources VALUES(?1,?2,?3,1,1)",
        params![
            folder.source.to_string(),
            folder.index.to_string(),
            registration.root
        ],
    )?;
    Ok(folder)
}

pub(super) fn request(
    registry: &ServiceRegistry,
    nonce: u8,
    operation: CatalogOperation,
) -> Result<CatalogRequest> {
    let (namespace, epoch) = registry.saved_request_epoch()?;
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

/// Preview and apply one reviewed change.
pub(super) fn apply(
    registry: &mut ServiceRegistry,
    nonce: u8,
    operation: CatalogOperation,
) -> Result<CatalogReceipt> {
    let request = request(registry, nonce, operation)?;
    let preview = registry.catalog_preview(&request)?.identity()?;
    registry.catalog_apply(&request, preview)
}

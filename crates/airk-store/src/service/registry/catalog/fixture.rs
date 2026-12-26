// SPDX-License-Identifier: Apache-2.0
//! Test rows only. They claim no native admission and no reviewed directory.
use super::{
    setup::{
        IndexSetupReceipt, IndexSetupRequest, NativeIndexPreparation, SetupCompletion,
        SetupPreparationReview, SetupSource,
    },
    *,
};
use airk_core::{
    catalog_management::{CatalogOperation, CatalogPreview, CatalogReceipt, CatalogRequest},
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

/// Reserve a folder as the product does. A folder enters an admitted catalog
/// only through its setup, which creates its registration and its index.
pub(super) fn reserve(
    registry: &mut ServiceRegistry,
    registration: &ProjectRegistration,
    name: &str,
    n: u8,
) -> Result<IndexSetupReceipt> {
    let (namespace, epoch) = registry.saved_request_epoch()?;
    registry.reserve_index_setup(&IndexSetupRequest {
        caller: Incarnation::from_bytes([73; 16]),
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([n; 16]),
        },
        expected_catalog_revision: state(&registry.connection)?.revision,
        name: name.into(),
        registration: registration.clone(),
        sources: vec![SetupSource {
            canonical_path: registration.root.clone(),
            aliases: vec![],
            owner: true,
        }],
        setup_watch: false,
        exclusions: vec![],
        moves: None,
        generated_files: None,
    })
}

/// The rest of the setup. It stands in for the native owner that prepares the
/// storage, so these tests say nothing about files.
pub(super) fn complete(
    registry: &mut ServiceRegistry,
    reserved: &IndexSetupReceipt,
) -> Result<IndexSetupReceipt> {
    let request = &reserved.request;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &NativeIndexPreparation::from_validated_native_review(
            request.registration.clone(),
            request.sources.clone(),
            Sha256Digest::from_bytes([75; 32]),
            Sha256Digest::from_bytes([76; 32]),
            SetupPreparationReview {
                expected_catalog_revision: reserved.catalog_revision,
                expected_source_revision: reserved.source_revision,
            },
        )?,
    )?;
    registry.complete_index_setup(
        request.caller,
        &request.key,
        reserved.request_digest,
        &SetupCompletion {
            legacy_adoption: None,
            prepared_digest: prepared.preparation.context("preparation")?.digest,
            expected_catalog_revision: prepared.catalog_revision,
            expected_source_revision: prepared.source_revision,
            exclusions: None,
        },
        None,
    )
}

/// The reviewed request that purges the retained index of a removed folder.
pub(super) fn purge_request(
    registry: &mut ServiceRegistry,
    index: IndexId,
    nonce: u8,
) -> Result<CatalogRequest> {
    let (namespace, epoch) = registry.saved_request_epoch()?;
    Ok(CatalogRequest {
        caller: Incarnation::from_bytes([90; 16]),
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        },
        expected_catalog_revision: state(&registry.connection)?.revision,
        operation: CatalogOperation::PurgeIndex {
            id: index,
            expected_definition_revision: operations::index_record(&registry.connection, index)?
                .definition_revision,
        },
    })
}

/// The user purges what a removed folder left; the removal owner deletes it.
pub(super) fn purge(registry: &mut ServiceRegistry, index: IndexId) -> Result<CatalogReceipt> {
    let request = purge_request(registry, index, 91)?;
    let preview = registry.catalog_preview(&request)?.identity()?;
    registry.catalog_apply(&request, preview)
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
    let reserved = reserve(registry, &registration, &format!("Folder {n}"), n)?;
    let ready = complete(registry, &reserved)?;
    Ok(Folder {
        index: ready.index_id,
        source: ready.source_ids[0],
        binding: registration.binding,
        root: path,
    })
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
    let reviewed = preview(registry, &request)?.identity()?;
    commit(registry, &request, reviewed)
}

/// Preview a change after a look of its own, as the service does.
pub(super) fn preview(
    registry: &mut ServiceRegistry,
    request: &CatalogRequest,
) -> Result<CatalogPreview> {
    look::look_here(registry, |registry| registry.catalog_preview(request))
}

/// Apply a reviewed change after another look.
pub(super) fn commit(
    registry: &mut ServiceRegistry,
    request: &CatalogRequest,
    reviewed: Sha256Digest,
) -> Result<CatalogReceipt> {
    look::look_here(registry, |registry| {
        registry.catalog_apply(request, reviewed)
    })
}

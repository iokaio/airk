// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    catalog_management::*,
    index_catalog::*,
    service::{ProjectRegistration, RequestKey},
};
use rusqlite::params;

/// Activated catalog with one index and one set.
fn seeded(authority: bool) -> Result<(tempfile::TempDir, ServiceRegistry)> {
    let root = tempfile::tempdir()?;
    let mut registry = ServiceRegistry::open(root.path(), Incarnation::from_bytes([1; 16]))?;
    fixture::admit(&registry.connection, true, u32::from(authority))?;
    let tx = registry.connection.transaction()?;
    let backing = ProjectRegistration::new(
        "/fixture/source".into(),
        "/fixture/data".into(),
        "described".into(),
    )?;
    tx.execute("INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4',?5,'Fixture',1,1,0,NULL,0,'complete')",
        params![index().to_string(),backing.binding.to_string(),backing.root,backing.data_root,backing.collection])?;
    tx.execute(
        "INSERT INTO query_projects VALUES(?1,'Fixture set',1,1,1)",
        [project().to_string()],
    )?;
    tx.commit()?;
    Ok((root, registry))
}
fn index() -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([20; 16]))
}
fn project() -> QueryProjectId {
    QueryProjectId::from_identity(Incarnation::from_bytes([6; 16]))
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
    Ok(CatalogRequest {
        caller: Incarnation::from_bytes([5; 16]),
        key: RequestKey {
            namespace: namespace.parse()?,
            epoch: u64::try_from(epoch)?,
            nonce: Incarnation::from_bytes([nonce; 16]),
        },
        expected_catalog_revision: state(&registry.connection)?.revision,
        operation,
    })
}
fn apply(registry: &mut ServiceRegistry, request: &CatalogRequest) -> Result<CatalogReceipt> {
    let preview = registry.catalog_preview(request)?;
    registry.catalog_apply(request, preview.identity()?)
}
fn run(
    registry: &mut ServiceRegistry,
    nonce: u8,
    operation: CatalogOperation,
) -> Result<CatalogReceipt> {
    let request = request(registry, nonce, operation)?;
    apply(registry, &request)
}
fn set_index(revision: u64, description: Option<&str>) -> Result<CatalogOperation> {
    Ok(CatalogOperation::SetIndexDescription {
        id: index(),
        expected_definition_revision: revision.try_into()?,
        description: description.map(Into::into),
    })
}
fn set_project(revision: u64, description: Option<&str>) -> Result<CatalogOperation> {
    Ok(CatalogOperation::SetProjectDescription {
        id: project(),
        expected_definition_revision: revision.try_into()?,
        description: description.map(Into::into),
    })
}
fn described(registry: &mut ServiceRegistry) -> Result<(IndexDefinition, QueryProject)> {
    let Some(CatalogItem::Index(index)) = registry
        .catalog_detail(&CatalogEntity::Index { id: index() }, None)?
        .item
    else {
        anyhow::bail!("index detail missing");
    };
    let Some(CatalogItem::Project(project)) = registry
        .catalog_detail(&CatalogEntity::Project { id: project() }, None)?
        .item
    else {
        anyhow::bail!("project detail missing");
    };
    Ok((index, project))
}

#[test]
fn a_preview_and_a_clear_keep_an_undescribed_entry_undescribed() -> Result<()> {
    let (_root, mut registry) = seeded(true)?;
    let set = request(&registry, 7, set_index(1, Some("Docs\nand code"))?)?;
    let preview = registry.catalog_preview(&set)?;
    let [CatalogItem::Index(after)] = preview.after.as_slice() else {
        anyhow::bail!("preview target missing");
    };
    assert_eq!(after.description.as_deref(), Some("Docs\nand code"));
    assert_eq!(after.definition_revision.get(), 2);
    assert_eq!(described(&mut registry)?.0.description, None);
    // A clear still fences and raises the revision.
    run(&mut registry, 8, set_index(1, None)?)?;
    run(&mut registry, 9, set_project(1, None)?)?;
    let (saved_index, saved_set) = described(&mut registry)?;
    assert_eq!(
        (
            saved_index.description.clone(),
            saved_index.definition_revision.get()
        ),
        (None, 2)
    );
    assert_eq!(
        (saved_set.description, saved_set.definition_revision.get()),
        (None, 2)
    );
    // Encodings of undescribed items carry no description field.
    assert!(!serde_json::to_string(&saved_index)?.contains("description"));
    Ok(())
}

#[test]
fn descriptions_are_written_replaced_cleared_and_removed_with_their_group() -> Result<()> {
    let (_root, mut registry) = seeded(true)?;
    let receipt = run(&mut registry, 7, set_index(1, Some("Index notes"))?)?;
    assert!(!receipt.authority_fence_required);
    run(&mut registry, 8, set_project(1, Some("Set notes"))?)?;
    let (saved_index, saved_set) = described(&mut registry)?;
    assert_eq!(saved_index.description.as_deref(), Some("Index notes"));
    assert_eq!(saved_set.description.as_deref(), Some("Set notes"));
    let page = registry.catalog_page(&CatalogPageRequest {
        kind: CatalogKind::Indexes,
        index_id: None,
        project_id: None,
        after: None,
        expected_catalog_revision: None,
        limit: 8,
        max_bytes: 4096,
    })?;
    assert_eq!(page.items, vec![CatalogItem::Index(saved_index.clone())]);
    // Replace, then clear with null.
    run(&mut registry, 9, set_index(2, Some("Replaced"))?)?;
    assert_eq!(
        described(&mut registry)?.0.description.as_deref(),
        Some("Replaced")
    );
    run(&mut registry, 10, set_index(3, None)?)?;
    let (saved_index, _) = described(&mut registry)?;
    assert_eq!(
        (
            saved_index.description.clone(),
            saved_index.definition_revision.get()
        ),
        (None, 4)
    );
    // Deleting a group removes its description with it.
    run(
        &mut registry,
        11,
        CatalogOperation::DeleteProject {
            id: project(),
            expected_definition_revision: 2u64.try_into()?,
            expected_scope_revision: CatalogRevision::INITIAL,
            expected_defaults_revision: CatalogRevision::INITIAL,
        },
    )?;
    let rows: i64 =
        registry
            .connection
            .query_row("SELECT count(*) FROM catalog_descriptions", [], |r| {
                r.get(0)
            })?;
    assert_eq!(rows, 0);
    Ok(())
}

#[test]
fn stale_tombstoned_and_invalid_edits_refuse_without_effect() -> Result<()> {
    let (_root, mut registry) = seeded(true)?;
    run(&mut registry, 7, set_index(1, Some("First"))?)?;
    let before = state(&registry.connection)?;
    // The definition revision fences the edit.
    let stale = request(&registry, 8, set_index(1, Some("Stale"))?)?;
    assert!(registry.catalog_preview(&stale).is_err());
    let stale = request(&registry, 9, set_project(2, Some("Stale"))?)?;
    assert!(registry.catalog_preview(&stale).is_err());
    // The core bound refuses before the store: blank, control, oversize.
    for text in ["  ", "tab\there", &"x".repeat(MAX_DESCRIPTION_BYTES + 1)] {
        assert!(
            request(&registry, 10, set_index(2, Some(text))?)?
                .validate()
                .is_err()
        );
    }
    registry.connection.execute(
        "UPDATE index_definitions SET tombstone=1 WHERE id=?1",
        [index().to_string()],
    )?;
    let retired = request(&registry, 11, set_index(2, Some("Retired"))?)?;
    assert!(registry.catalog_preview(&retired).is_err());
    assert_eq!(state(&registry.connection)?, before);
    Ok(())
}

#[test]
fn authority_zero_refuses_a_description() -> Result<()> {
    let (_root, mut registry) = seeded(false)?;
    let set = request(&registry, 7, set_index(1, Some("Notes"))?)?;
    assert!(registry.catalog_preview(&set).is_err());
    let rows: i64 =
        registry
            .connection
            .query_row("SELECT count(*) FROM catalog_descriptions", [], |row| {
                row.get(0)
            })?;
    assert_eq!(rows, 0);
    Ok(())
}

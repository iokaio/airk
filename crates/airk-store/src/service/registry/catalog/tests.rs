// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::service::ProjectRegistration;
use rusqlite::params;

fn registry() -> Result<(tempfile::TempDir, ServiceRegistry)> {
    let root = tempfile::tempdir()?;
    let registry = ServiceRegistry::open(root.path(), Incarnation::from_bytes([1; 16]))?;
    Ok((root, registry))
}

#[test]
fn aggregate_catalog_capacity_failure_rolls_back_without_evicting_existing_metadata() -> Result<()>
{
    let (_root, mut registry) = registry()?;
    install(&mut registry)?;
    let original = insert_index(&registry)?;
    let tx = registry.connection.transaction()?;
    let path_suffix = "x".repeat(32700);
    let mut full = false;
    'indexes: for number in 0u128..128 {
        let index = format!(
            "idx_{}",
            Incarnation::from_bytes((1000 + number).to_be_bytes())
        );
        let backing = ProjectRegistration::new(
            format!("/fictional/{number}"),
            format!("/fictional/data/{number}"),
            "capacity".into(),
        )?;
        tx.execute("INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4',?5,'Capacity fixture',1,1,0,NULL,0,'pending_metadata')",params![index,backing.binding.to_string(),backing.root,backing.data_root,backing.collection])?;
        for root in 0u128..17 {
            let source = format!(
                "src_{}",
                Incarnation::from_bytes((1000 + number * 17 + root).to_be_bytes())
            );
            match tx.execute(
                "INSERT INTO index_sources VALUES(?1,?2,?3,?4,1)",
                params![
                    source,
                    index,
                    format!("/fictional/{root}/{path_suffix}"),
                    root == 0
                ],
            ) {
                Ok(_) => {}
                Err(error) if error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) => {
                    full = true;
                    break 'indexes;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
    assert!(
        full,
        "fixture must reach the real aggregate 32 MiB registry limit"
    );
    drop(tx);
    assert_eq!(
        registry
            .connection
            .query_row("SELECT count(*) FROM index_definitions", [], |row| row
                .get::<_, i64>(0))?,
        1
    );
    assert_eq!(
        registry
            .connection
            .query_row("SELECT id FROM index_definitions", [], |row| row
                .get::<_, String>(0))?,
        original
    );
    assert_eq!(
        registry
            .connection
            .query_row("SELECT count(*) FROM projects", [], |row| row
                .get::<_, i64>(0))?,
        1
    );
    assert_eq!(
        registry
            .connection
            .query_row("SELECT count(*) FROM index_sources", [], |row| row
                .get::<_, i64>(0))?,
        0
    );
    let pages: i64 = registry
        .connection
        .pragma_query_value(None, "page_count", |row| row.get(0))?;
    assert!(pages <= 8192);
    registry_rows::integrity(&registry.connection)?;
    Ok(())
}
fn install(registry: &mut ServiceRegistry) -> Result<()> {
    let namespace = registry.incarnation()?;
    fixture::admit(&registry.connection, false, 0)?;
    assert_eq!(state(&registry.connection)?.namespace, namespace);
    Ok(())
}
fn insert_index(registry: &ServiceRegistry) -> Result<String> {
    let backing = ProjectRegistration::new(
        "/fictional/unavailable".into(),
        "/fictional/storage".into(),
        "fixture".into(),
    )?;
    registry.connection.execute(
        "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,0,0,1)",
        params![backing.binding.to_string(), serde_json::to_vec(&backing)?],
    )?;
    let id = format!("idx_{}", Incarnation::from_bytes([4; 16]));
    registry.connection.execute("INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,'Original',1,1,0,NULL,0,'complete')",params![id,backing.binding.to_string(),backing.root,backing.data_root,backing.collection])?;
    Ok(id)
}

/// The tables and keys of schema 15, written out here rather than read from the
/// compiled layout.
#[test]
fn a_new_registry_has_the_complete_schema_and_no_catalog() -> Result<()> {
    let (root, registry) = registry()?;
    let db = &registry.connection;
    let tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(
        tables,
        [
            "agent_availability",
            "agent_availability_exclusions",
            "agent_availability_fence",
            "agent_availability_retired",
            "agent_availability_roots",
            "catalog_descriptions",
            "context_default_indexes",
            "context_projects",
            "group_rules",
            "index_catalog_meta",
            "index_contexts",
            "index_definitions",
            "index_operation_receipts",
            "index_source_aliases",
            "index_source_policies",
            "index_sources",
            "project_default_indexes",
            "projects",
            "query_projects",
            "service_background",
            "service_background_audit",
            "service_configuration",
            "service_events",
            "service_inspections",
            "service_installed_locations",
            "service_job_cancellation",
            "service_job_recovery",
            "service_job_source",
            "service_jobs",
            "service_lifecycle",
            "service_lifecycle_state",
            "service_maintenance",
            "service_meta",
            "service_plan_items",
            "service_plan_jobs",
            "service_plan_requests",
            "service_plans",
            "service_private_paths",
            "service_progress",
            "service_recovery_budget",
            "service_removed_projects",
            "service_requests",
            "service_retry_requests",
            "service_source_outcomes",
            "service_watch",
            "service_watch_events",
            "service_watch_traversal",
        ]
    );
    let columns = |table: &str| -> Result<Vec<(String, i64)>> {
        Ok(db
            .prepare(&format!("SELECT name,pk FROM pragma_table_info('{table}')"))?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    };
    for (table, expected) in [
        (
            "group_rules",
            &[
                ("project_id", 1),
                ("id", 2),
                ("index_id", 0),
                ("source_id", 0),
                ("mode", 0),
                ("path", 0),
                ("witness", 0),
                ("review", 0),
            ][..],
        ),
        (
            "agent_availability",
            &[
                ("index_id", 1),
                ("enabled", 0),
                ("revision", 0),
                ("review", 0),
            ],
        ),
        (
            "agent_availability_roots",
            &[("index_id", 1), ("source_id", 2), ("witness", 0)],
        ),
        (
            "agent_availability_exclusions",
            &[
                ("index_id", 1),
                ("id", 2),
                ("source_id", 0),
                ("path", 0),
                ("witness", 0),
            ],
        ),
        (
            "agent_availability_retired",
            &[
                ("index_id", 1),
                ("source_id", 2),
                ("path", 3),
                ("holder", 4),
                ("baseline", 0),
            ],
        ),
        ("agent_availability_fence", &[("id", 1), ("revision", 0)]),
        ("service_installed_locations", &[("role", 1), ("path", 0)]),
        (
            "service_lifecycle_state",
            &[
                ("id", 1),
                ("stopped", 0),
                ("instance", 0),
                ("keep_running", 0),
            ],
        ),
    ] {
        let expected: Vec<_> = expected
            .iter()
            .map(|(name, key)| (name.to_string(), *key))
            .collect();
        assert_eq!(columns(table)?, expected, "{table}");
    }
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
        15
    );
    assert!(registry.catalog_state()?.is_none());
    assert!(
        ServiceRegistry::open_saved(root.path())?
            .catalog_state()?
            .is_none()
    );
    Ok(())
}

#[test]
fn rules_and_choices_outside_the_contract_cannot_be_stored() -> Result<()> {
    let (_root, mut registry) = registry()?;
    install(&mut registry)?;
    let index = insert_index(&registry)?;
    let db = &registry.connection;
    let group = format!("prj_{}", "5".repeat(32));
    db.execute(
        "INSERT INTO query_projects VALUES(?1,'Group',1,1,1)",
        [&group],
    )?;
    let source = format!("src_{}", "6".repeat(32));
    let rule = |id: &str, mode: &str, path: &str, review: Option<&str>| {
        db.execute(
            "INSERT INTO group_rules VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![group, id, index, source, mode, path, "a".repeat(64), review],
        )
    };
    let id = |n: u32| format!("rule_{n:032x}");
    for (id, mode, review) in [
        (id(1), "exact", None),
        (id(1), "group", None),
        (id(1), "subtree", Some("moved")),
        ("rule_1".into(), "subtree", None),
    ] {
        assert!(rule(&id, mode, "apps", review).is_err(), "{id} {mode}");
    }
    // A rule may name a folder and root that are not registered.
    for n in 0..128 {
        rule(&id(n), "subtree", &format!("d{n}"), None)?;
    }
    assert!(rule(&id(128), "subtree", "one-too-many", None).is_err());
    for (enabled, review) in [(0, Some("root_replaced")), (1, Some("location_missing"))] {
        assert!(
            db.execute(
                "INSERT INTO agent_availability VALUES(?1,?2,1,?3)",
                params![index, enabled, review]
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn full_shape_rejects_missing_reverse_indexes_and_extra_triggers() -> Result<()> {
    let (_root, mut registry) = registry()?;
    install(&mut registry)?;
    registry
        .connection
        .execute_batch("DROP INDEX group_rule_folders;")?;
    assert!(validate_existing(&registry.connection).is_err());
    registry
        .connection
        .execute_batch("CREATE INDEX group_rule_folders ON group_rules(index_id,project_id);")?;
    validate_existing(&registry.connection)?;
    registry.connection.execute_batch("CREATE TRIGGER unknown_catalog_trigger AFTER UPDATE ON query_projects BEGIN SELECT 1; END;")?;
    assert!(validate_existing(&registry.connection).is_err());
    Ok(())
}

#[test]
fn registration_purge_and_project_deletion_preserve_the_shared_index_identity() -> Result<()> {
    let (_root, mut registry) = registry()?;
    install(&mut registry)?;
    let index = insert_index(&registry)?;
    let mut projects = Vec::new();
    for n in [5, 6] {
        let project = format!("prj_{}", Incarnation::from_bytes([n; 16]));
        registry.connection.execute(
            "INSERT INTO query_projects VALUES(?1,'Project',1,1,1)",
            [&project],
        )?;
        fixture::rule(
            &registry.connection,
            project.parse()?,
            &airk_core::location_selection::Location {
                index_id: index.parse()?,
                source_root_id: format!("src_{}", "7".repeat(32)).parse()?,
                path: String::new(),
            },
            airk_core::group_rules::RuleMode::Subtree,
        )?;
        projects.push(project);
    }
    registry
        .connection
        .execute("DELETE FROM query_projects WHERE id=?1", [&projects[0]])?;
    assert_eq!(
        registry.connection.query_row(
            "SELECT count(*) FROM group_rules WHERE index_id=?1",
            [&index],
            |row| row.get::<_, i64>(0)
        )?,
        1
    );
    registry.connection.execute("DELETE FROM projects", [])?;
    let (binding, active): (String, Option<String>) = registry.connection.query_row(
        "SELECT legacy_binding,active_registration FROM index_definitions WHERE id=?1",
        [&index],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(binding.len(), 64);
    assert!(active.is_none());
    assert!(
        registry
            .connection
            .execute(
                "UPDATE index_definitions SET collection='other' WHERE id=?1",
                [&index]
            )
            .is_err()
    );
    assert_eq!(
        registry
            .connection
            .query_row("SELECT count(*) FROM index_definitions", [], |row| row
                .get::<_, i64>(0))?,
        1
    );
    Ok(())
}

#[test]
fn first_settled_new_or_legacy_write_records_the_no_restore_barrier() -> Result<()> {
    for legacy in [false, true] {
        let (_root, mut registry) = registry()?;
        install(&mut registry)?;
        insert_index(&registry)?;
        assert!(!state(&registry.connection)?.accepted_new_writes);
        registry
            .connection
            .execute("UPDATE index_catalog_meta SET activated=1 WHERE id=1", [])?;
        {
            let tx = registry.connection.transaction()?;
            tx.execute(
                if legacy {
                    "UPDATE projects SET paused=1"
                } else {
                    "UPDATE index_definitions SET name='Edited'"
                },
                [],
            )?;
            assert!(state(&tx)?.accepted_new_writes);
            tx.rollback()?;
        }
        assert!(
            !state(&registry.connection)?.accepted_new_writes,
            "rolled-back work must not settle the barrier"
        );
        registry.connection.execute(
            if legacy {
                "UPDATE projects SET paused=1"
            } else {
                "UPDATE index_definitions SET name='Edited'"
            },
            [],
        )?;
        assert!(state(&registry.connection)?.accepted_new_writes);
    }
    Ok(())
}

#[test]
fn ordinary_opens_refuse_pending_or_unknown_catalogs_without_mutating_them() -> Result<()> {
    let (root, mut registry) = registry()?;
    install(&mut registry)?;
    let namespace = registry.incarnation()?;
    let path = root.path().join("service-1.4.sqlite3");
    let before = std::fs::read(&path)?;
    assert!(ServiceRegistry::open_saved(root.path()).is_err());
    assert!(ServiceRegistry::open(root.path(), namespace).is_err());
    assert_eq!(std::fs::read(&path)?, before);
    registry
        .connection
        .execute("UPDATE index_catalog_meta SET activated=1 WHERE id=1", [])?;
    assert!(
        ServiceRegistry::open_saved(root.path())?
            .catalog_state()?
            .unwrap()
            .activated
    );
    assert!(
        ServiceRegistry::open(root.path(), namespace)?
            .catalog_state()?
            .unwrap()
            .activated
    );
    // No marker outside the supported contracts opens, and nothing changes.
    for policy in [2_i64, i64::MAX] {
        registry.connection.execute(
            "UPDATE index_catalog_meta SET authority_contract=1,policy_contract=?1 WHERE id=1",
            [policy],
        )?;
        let before = root_snapshot(root.path())?;
        assert!(ServiceRegistry::open_saved(root.path()).is_err());
        assert!(ServiceRegistry::open(root.path(), namespace).is_err());
        assert_eq!(root_snapshot(root.path())?, before);
    }
    for policy in [0, 1] {
        registry.connection.execute(
            "UPDATE index_catalog_meta SET policy_contract=?1 WHERE id=1",
            [policy],
        )?;
        for state in [
            ServiceRegistry::open_saved(root.path())?.catalog_state()?,
            ServiceRegistry::open(root.path(), namespace)?.catalog_state()?,
        ] {
            assert_eq!(state.unwrap().policy_contract, policy);
        }
    }
    Ok(())
}

/// Every file under the registry root, with its bytes.
fn root_snapshot(
    root: &std::path::Path,
) -> Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>> {
    snapshot(root, |_| true)
}

/// A file that is left out is not opened: Windows refuses to read a lock file
/// while its owner holds it.
fn snapshot(
    root: &std::path::Path,
    wanted: impl Fn(&std::path::Path) -> bool,
) -> Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>> {
    let mut files = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if wanted(&path) {
                files.insert(path.clone(), std::fs::read(&path)?);
            }
        }
    }
    Ok(files)
}

/// No older or newer registry is read, migrated or created again.
#[test]
fn another_schema_is_refused_with_the_recovery_and_left_unchanged() -> Result<()> {
    for found in [1_i64, 13, 14, 16] {
        let root = tempfile::tempdir()?;
        let namespace = Incarnation::from_bytes([1; 16]);
        drop(ServiceRegistry::open(root.path(), namespace)?);
        let database = rusqlite::Connection::open(root.path().join("service-1.4.sqlite3"))?;
        database.execute_batch("DROP TABLE group_rules; CREATE TABLE older(id TEXT);")?;
        database.pragma_update(None, "user_version", found)?;
        drop(database);
        let before = root_snapshot(root.path())?;
        for error in [
            ServiceRegistry::open(root.path(), namespace).err(),
            ServiceRegistry::open_saved(root.path()).err(),
            super::super::retained_namespace(root.path()).err(),
        ] {
            let error = error.context("another schema opened")?;
            assert_eq!(
                error.downcast_ref::<RegistrySchemaUnsupported>(),
                Some(&RegistrySchemaUnsupported { found }),
                "{error:#}"
            );
            assert_eq!(
                error.to_string(),
                format!(
                    "service_registry_schema_unsupported: this library uses registry schema {found}, and this AIRK reads only schema 15. It was left unchanged. Uninstall AIRK and choose Remove everything, then install it again and add your folders"
                )
            );
        }
        assert_eq!(root_snapshot(root.path())?, before);
    }
    Ok(())
}

/// The registry files that the version check must leave as they were.
fn registry_files(
    root: &std::path::Path,
) -> Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>> {
    snapshot(root, |path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name.starts_with("service-1.4.sqlite3")
                    || name == "service-1.4.owner.json"
                    || name == "index-catalog-genesis.json"
            })
    })
}

/// An older registry, alone or with the files that an interrupted writer
/// leaves beside it, is refused by service startup, setup, the stopped-service
/// lifecycle and the owned recovery of setup before any of them opens it for
/// writing, and every registry file keeps its bytes.
#[test]
fn an_older_registry_with_its_sidecars_is_refused_everywhere_and_left_unchanged() -> Result<()> {
    use super::genesis::CatalogGenesis;
    use crate::service::ServiceLease;
    let installer = Sha256Digest::from_bytes([31; 32]);
    let operation = Incarnation::from_bytes([32; 16]);
    let sidecars: [&[(&str, &[u8])]; 3] = [
        &[],
        &[("-journal", b"an interrupted writer's rollback journal")],
        &[
            ("-wal", b"an interrupted writer's log"),
            ("-shm", b"shared"),
        ],
    ];
    for (found, sidecars) in [12_i64, 13]
        .into_iter()
        .flat_map(|found| sidecars.iter().map(move |sidecars| (found, sidecars)))
    {
        for pending_setup in [false, true] {
            let root = tempfile::tempdir()?;
            let namespace = Incarnation::from_bytes([1; 16]);
            drop(ServiceRegistry::open(root.path(), namespace)?);
            if pending_setup {
                // Setup was admitted and fenced, so its next start runs the
                // owned recovery.
                drop(CatalogGenesis::begin(
                    ServiceLease::acquire(root.path())?,
                    installer,
                    operation,
                )?);
            }
            let database = rusqlite::Connection::open(root.path().join("service-1.4.sqlite3"))?;
            database.execute_batch("DROP TABLE group_rules; CREATE TABLE older(id TEXT);")?;
            database.pragma_update(None, "user_version", found)?;
            drop(database);
            for (suffix, bytes) in *sidecars {
                std::fs::write(
                    root.path().join(format!("service-1.4.sqlite3{suffix}")),
                    bytes,
                )?;
            }
            let lease = ServiceLease::acquire(root.path())?;
            let before = registry_files(root.path())?;
            let refusals = [
                (
                    "startup",
                    ServiceRegistry::open_for_service(&lease, namespace).err(),
                ),
                ("saved read", ServiceRegistry::open_saved(root.path()).err()),
                (
                    "stopped recovery",
                    ServiceRegistry::recover_existing_after_stop(&lease, namespace).err(),
                ),
                (
                    "stopped log",
                    ServiceRegistry::recover_wal_after_stop(&lease).err(),
                ),
            ];
            for (entry, error) in refusals {
                let error = error.with_context(|| format!("{entry} opened schema {found}"))?;
                assert_eq!(
                    error.downcast_ref::<RegistrySchemaUnsupported>(),
                    Some(&RegistrySchemaUnsupported { found }),
                    "{entry}: {error:#}"
                );
            }
            drop(lease);
            let setup =
                CatalogGenesis::begin(ServiceLease::acquire(root.path())?, installer, operation)
                    .err()
                    .with_context(|| format!("setup opened schema {found}"))?;
            assert_eq!(
                setup.downcast_ref::<RegistrySchemaUnsupported>(),
                Some(&RegistrySchemaUnsupported { found }),
                "setup, pending {pending_setup}: {setup:#}"
            );
            assert_eq!(
                registry_files(root.path())?,
                before,
                "schema {found}, sidecars {sidecars:?}, pending {pending_setup}"
            );
        }
    }
    Ok(())
}

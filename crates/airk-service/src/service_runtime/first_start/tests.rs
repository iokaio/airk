// SPDX-License-Identifier: Apache-2.0
use super::*;
use anyhow::Context;
use std::fs;

fn registry_bytes(root: &Path) -> Result<Vec<u8>> {
    Ok(fs::read(root.join(REGISTRY))?)
}

#[test]
fn an_admitted_first_start_gives_a_fresh_root_an_activated_catalog_once() -> Result<()> {
    let root = airk_host::test_support::tempdir()?;
    let lease = ServiceLease::acquire(root.path())?;
    let control = lease.root().to_path_buf();
    let lease = ensure_catalog(lease)?;
    assert_eq!(lease.root(), control, "the same lease comes back");
    let catalog = ServiceRegistry::open_saved(&control)?
        .catalog_state()?
        .context("fresh Genesis created no catalog")?;
    assert_eq!(catalog.authority_contract, 1);
    assert!(catalog.activated, "the catalog is activated");
    assert_eq!(
        genesis::pending(&control)?.map(|receipt| receipt.stage),
        Some(GenesisStage::Settled)
    );
    // A later start leaves an existing catalog untouched.
    let before = registry_bytes(&control)?;
    let lease = ensure_catalog(lease)?;
    assert_eq!(registry_bytes(&control)?, before);
    drop(lease);
    Ok(())
}

#[test]
fn a_used_root_without_a_catalog_is_refused_without_writing() -> Result<()> {
    let root = airk_host::test_support::tempdir()?;
    let lease = ServiceLease::acquire(root.path())?;
    let control = lease.root().to_path_buf();
    let instance = airk_kernel::service_broker::new_instance_id()?;
    // A service that ran on this root without a catalog recorded its instance.
    ServiceRegistry::open(&control, instance)?.record_service_instance(&lease, instance)?;
    let before = registry_bytes(&control)?;
    let Err(error) = ensure_catalog(lease) else {
        panic!("a used root must be refused");
    };
    assert!(
        error
            .chain()
            .any(|cause| cause.to_string().starts_with(REFUSED)),
        "{error:#}"
    );
    assert_eq!(registry_bytes(&control)?, before);
    assert!(
        ServiceRegistry::open_saved(&control)?
            .catalog_state()?
            .is_none()
    );
    Ok(())
}

/// Rows of an earlier service refuse like its history. No later start can
/// change them, so the reason must not promise one.
#[test]
fn a_registry_with_old_jobs_and_no_history_is_refused_without_writing() -> Result<()> {
    let root = airk_host::test_support::tempdir()?;
    let lease = ServiceLease::acquire(root.path())?;
    let control = lease.root().to_path_buf();
    let instance = airk_kernel::service_broker::new_instance_id()?;
    drop(ServiceRegistry::open(&control, instance)?);
    let database = rusqlite::Connection::open(control.join(REGISTRY))?;
    database.pragma_update(None, "foreign_keys", false)?;
    database.execute(
        "INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) \
         VALUES(?1,?2,'index','complete',0,1)",
        ["11".repeat(32), "22".repeat(32)],
    )?;
    drop(database);
    let before = registry_bytes(&control)?;
    let Err(error) = ensure_catalog(lease) else {
        panic!("a used root must be refused");
    };
    assert!(error.is::<GenesisRefused>(), "{error:#}");
    assert_eq!(
        error.to_string(),
        "catalog_genesis_refused: this AIRK Service state has no index catalog and cannot be \
         given one; it was used or left half-prepared by another build. Uninstall AIRK Service, \
         choose to delete its data, and install it again"
    );
    assert_eq!(registry_bytes(&control)?, before);
    assert!(genesis::pending(&control)?.is_none());
    Ok(())
}

#[test]
fn an_interrupted_first_start_genesis_completes_on_the_next_start() -> Result<()> {
    let root = airk_host::test_support::tempdir()?;
    let lease = ServiceLease::acquire(root.path())?;
    let control = lease.root().to_path_buf();
    // A first start that stopped after writing the catalog (a crash, a killed
    // process).
    let installer = airk_host::runtime_pair::engine_identity()?;
    let operation = airk_kernel::service_broker::new_instance_id()?;
    let mut interrupted = CatalogGenesis::begin(lease, installer, operation)?;
    interrupted.initialize()?;
    let lease = interrupted.into_service_lease();
    assert_ne!(
        genesis::pending(&control)?.map(|receipt| receipt.stage),
        Some(GenesisStage::Settled)
    );
    let lease = ensure_catalog(lease)?;
    let catalog = ServiceRegistry::open_saved(&control)?
        .catalog_state()?
        .context("the resumed Genesis created no catalog")?;
    assert!(catalog.activated);
    assert_eq!(
        genesis::pending(&control)?.map(|receipt| receipt.stage),
        Some(GenesisStage::Settled)
    );
    drop(lease);
    Ok(())
}

/// Service startup refuses an older registry, with or without the files an
/// interrupted writer leaves beside it, before anything opens it for writing.
#[test]
fn startup_refuses_an_older_registry_and_leaves_its_files_unchanged() -> Result<()> {
    for sidecars in [
        &[][..],
        &[("-journal", &b"an interrupted writer's rollback journal"[..])][..],
        &[
            ("-wal", &b"an interrupted writer's log"[..]),
            ("-shm", &b"shared"[..]),
        ][..],
    ] {
        let root = airk_host::test_support::tempdir()?;
        let lease = ServiceLease::acquire(root.path())?;
        let control = lease.root().to_path_buf();
        drop(ServiceRegistry::open(
            &control,
            airk_kernel::service_broker::new_instance_id()?,
        )?);
        let database = rusqlite::Connection::open(control.join(REGISTRY))?;
        database.execute_batch("DROP TABLE group_rules; CREATE TABLE older(id TEXT);")?;
        database.pragma_update(None, "user_version", 13)?;
        drop(database);
        for (suffix, bytes) in sidecars {
            fs::write(control.join(format!("{REGISTRY}{suffix}")), bytes)?;
        }
        let files = |control: &Path| -> Result<Vec<(String, Vec<u8>)>> {
            let mut files = Vec::new();
            for suffix in ["", "-journal", "-wal", "-shm"] {
                let path = control.join(format!("{REGISTRY}{suffix}"));
                if path.try_exists()? {
                    files.push((suffix.to_owned(), fs::read(path)?));
                }
            }
            Ok(files)
        };
        let before = files(&control)?;
        let Err(error) = ensure_catalog(lease) else {
            panic!("an older registry must be refused");
        };
        assert!(
            error.chain().any(|cause| cause
                .to_string()
                .starts_with("service_registry_schema_unsupported:")),
            "{error:#}"
        );
        assert_eq!(files(&control)?, before);
    }
    Ok(())
}

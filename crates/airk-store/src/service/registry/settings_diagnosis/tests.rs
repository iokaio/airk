// SPDX-License-Identifier: Apache-2.0
use super::*;

fn saved() -> Result<tempfile::TempDir> {
    let root = tempfile::tempdir()?;
    let registry = ServiceRegistry::open(root.path(), Incarnation::from_bytes([33; 16]))?;
    catalog::fixture::admit(&registry.connection, true, 1)?;
    Ok(root)
}

fn snapshot(root: &Path) -> Result<std::collections::BTreeMap<std::ffi::OsString, Vec<u8>>> {
    fs::read_dir(root)?
        .map(|entry| {
            let entry = entry?;
            let bytes = if entry.metadata()?.len() == 0 {
                Vec::new()
            } else {
                fs::read(entry.path())?
            };
            Ok((entry.file_name(), bytes))
        })
        .collect()
}

#[test]
fn healthy_settings_do_not_create_locks_or_change_files() -> Result<()> {
    let root = saved()?;
    let before = snapshot(root.path())?;
    assert_eq!(
        ServiceRegistry::diagnose_existing_settings(root.path()),
        SettingsDiagnosis::Healthy
    );
    assert_eq!(before, snapshot(root.path())?);
    Ok(())
}

#[test]
fn missing_settings_distinguish_residue_and_orphaned_wal() -> Result<()> {
    let root = tempfile::tempdir()?;
    let check = || ServiceRegistry::diagnose_existing_settings(root.path());
    assert_eq!(
        check(),
        SettingsDiagnosis::Missing {
            has_leftover_state_files: false
        }
    );
    assert!(snapshot(root.path())?.is_empty());
    for file in [OWNER, GENESIS, live_wal::SHARED, JOURNAL] {
        fs::write(root.path().join(file), b"leftover")?;
        assert_eq!(
            check(),
            SettingsDiagnosis::Missing {
                has_leftover_state_files: true
            },
            "{file}"
        );
        fs::remove_file(root.path().join(file))?;
    }
    fs::write(root.path().join(live_wal::LOG), b"leftover")?;
    let before = snapshot(root.path())?;
    assert!(matches!(check(), SettingsDiagnosis::Damaged { .. }));
    assert_eq!(before, snapshot(root.path())?);
    Ok(())
}

#[test]
fn short_invalid_and_physically_corrupt_database_show_damage() -> Result<()> {
    let root = saved()?;
    let path = root.path().join(live_wal::DATABASE);
    let valid = fs::read(&path)?;
    let mut invalid_header = valid.clone();
    invalid_header[0] = 0;
    let mut corrupt_page = valid.clone();
    corrupt_page[100] = 0;
    for bytes in [&valid[..83], &invalid_header, &corrupt_page] {
        fs::write(&path, bytes)?;
        let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
        assert!(
            matches!(diagnosis, SettingsDiagnosis::Damaged { .. }),
            "{diagnosis:?}"
        );
        assert_eq!(fs::read(&path)?, bytes);
    }
    Ok(())
}

#[test]
fn missing_core_table_and_truncated_owned_receipt_show_damage() -> Result<()> {
    let root = saved()?;
    let owner = root.path().join(OWNER);
    fs::write(&owner, b"{")?;
    let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
    assert!(
        matches!(diagnosis, SettingsDiagnosis::Damaged { .. }),
        "{diagnosis:?}"
    );
    assert_eq!(fs::read(owner)?, b"{");
    let root = saved()?;
    Connection::open(root.path().join(live_wal::DATABASE))?
        .execute_batch("DROP TABLE service_meta")?;
    let before = snapshot(root.path())?;
    let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
    assert!(
        matches!(diagnosis, SettingsDiagnosis::Damaged { .. }),
        "{diagnosis:?}"
    );
    assert_eq!(before, snapshot(root.path())?);
    Ok(())
}

#[test]
fn native_ownership_locks_take_precedence_over_damage() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join(live_wal::DATABASE), b"short")?;
    let worker = format!("worker-1.4-{}.lock", "a".repeat(64));
    for name in [
        "instance-1.4.lock",
        "embedding-1.4.lock",
        "source-watch-1.4.lock",
        &worker,
    ] {
        let lock = crate::store_fs::acquire_file(root.path(), name)?;
        let before = snapshot(root.path())?;
        let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
        assert!(
            matches!(diagnosis, SettingsDiagnosis::LockedOrUnreadable { .. }),
            "{name}: {diagnosis:?}"
        );
        assert_eq!(before, snapshot(root.path())?);
        drop(lock);
    }
    assert!(matches!(
        ServiceRegistry::diagnose_existing_settings(root.path()),
        SettingsDiagnosis::Damaged { .. }
    ));
    Ok(())
}

#[test]
fn sqlite_writer_takes_precedence_over_a_corrupt_owner() -> Result<()> {
    let root = saved()?;
    fs::write(root.path().join(OWNER), b"{")?;
    let writer = Connection::open(root.path().join(live_wal::DATABASE))?;
    writer.execute_batch("BEGIN IMMEDIATE")?;
    let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
    assert!(
        matches!(diagnosis, SettingsDiagnosis::LockedOrUnreadable { .. }),
        "{diagnosis:?}"
    );
    writer.execute_batch("ROLLBACK")?;
    Ok(())
}

#[test]
fn newer_contract_or_application_takes_precedence_over_a_corrupt_owner() -> Result<()> {
    for statement in [
        "PRAGMA user_version=65535",
        "UPDATE index_catalog_meta SET authority_contract=65535 WHERE id=1",
        "PRAGMA application_id=1",
    ] {
        let root = saved()?;
        Connection::open(root.path().join(live_wal::DATABASE))?.execute_batch(statement)?;
        fs::write(root.path().join(OWNER), b"{")?;
        let before = snapshot(root.path())?;
        let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
        assert!(
            matches!(diagnosis, SettingsDiagnosis::UnsupportedFormat { .. }),
            "{statement}: {diagnosis:?}"
        );
        assert_eq!(before, snapshot(root.path())?);
    }
    Ok(())
}

#[test]
fn an_aliased_database_is_unreadable() -> Result<()> {
    let root = saved()?;
    fs::hard_link(
        root.path().join(live_wal::DATABASE),
        root.path().join("alias"),
    )?;
    let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
    assert!(
        matches!(diagnosis, SettingsDiagnosis::LockedOrUnreadable { .. }),
        "{diagnosis:?}"
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_sharing_violation_is_unreadable() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let root = saved()?;
    let _holder = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(root.path().join(live_wal::DATABASE))?;
    let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
    assert!(
        matches!(diagnosis, SettingsDiagnosis::LockedOrUnreadable { .. }),
        "{diagnosis:?}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn owner_cannot_read_settings_file_without_permission() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let root = saved()?;
    let path = root.path().join(live_wal::DATABASE);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000))?;
    assert!(fs::File::open(&path).is_err(), "run as the logged-in user");
    let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
    assert!(
        matches!(diagnosis, SettingsDiagnosis::LockedOrUnreadable { .. }),
        "{diagnosis:?}"
    );
    Ok(())
}

#[test]
fn clean_sqlite_close_without_a_log_keeps_healthy_settings() -> Result<()> {
    let root = saved()?;
    {
        let connection = Connection::open(root.path().join(live_wal::DATABASE))?;
        connection.execute_batch(
            "PRAGMA journal_mode=WAL; UPDATE service_meta SET revision=revision+1 WHERE id=1",
        )?;
    }
    assert!(!root.path().join(live_wal::LOG).exists());
    assert!(!root.path().join(live_wal::SHARED).exists());
    let before = snapshot(root.path())?;
    assert_eq!(
        ServiceRegistry::diagnose_existing_settings(root.path()),
        SettingsDiagnosis::Healthy
    );
    assert_eq!(before, snapshot(root.path())?);
    let lease = crate::service::ServiceLease::acquire(root.path())?;
    let error = ServiceRegistry::open_for_service(&lease, Incarnation::from_bytes([33; 16]))
        .err()
        .context("a clean SQLite close unexpectedly met the service startup WAL policy")?;
    assert!(
        format!("{error:#}").contains("registry_wal_recovery_required"),
        "{error:#}"
    );
    Ok(())
}

#[test]
fn stopped_native_wal_with_missing_or_damaged_log_offers_recovery() -> Result<()> {
    for fault in ["missing", "header", "frame"] {
        let root = saved()?;
        let canonical_root = root.path().canonicalize()?;
        let database = canonical_root.join(live_wal::DATABASE);
        let log = canonical_root.join(live_wal::LOG);
        {
            let connection = live_wal::open(
                &database,
                OpenFlags::SQLITE_OPEN_READ_WRITE,
                live_wal::Mode::Wal,
            )?;
            connection.execute_batch(
                "PRAGMA journal_mode=WAL; UPDATE service_meta SET revision=revision+1 WHERE id=1",
            )?;
        }
        assert!(root.path().join(live_wal::SHARED).is_file());
        let mut bytes = fs::read(&log)?;
        assert!(bytes.len() >= 32 + 24 + 4096);
        match fault {
            "missing" => fs::remove_file(&log)?,
            "header" => {
                bytes[0] = 0;
                fs::write(&log, &bytes)?;
            }
            "frame" => {
                bytes[72] ^= 1;
                fs::write(&log, &bytes)?;
            }
            _ => unreachable!(),
        }
        let before = snapshot(root.path())?;
        let lock = crate::store_fs::acquire_file(root.path(), "instance-1.4.lock")?;
        let diagnose = || ServiceRegistry::diagnose_existing_settings(root.path());
        assert!(
            matches!(diagnose(), SettingsDiagnosis::LockedOrUnreadable { .. }),
            "{fault}"
        );
        drop(lock);
        let diagnosed = diagnose();
        assert!(
            matches!(diagnosed, SettingsDiagnosis::Damaged { .. }),
            "{fault}: {diagnosed:?}"
        );
        fs::remove_file(root.path().join("instance-1.4.lock"))?;
        assert_eq!(before, snapshot(root.path())?);
    }
    Ok(())
}

#[test]
fn wal_diagnosis_reads_commits_without_changing_a_source_sidecar() -> Result<()> {
    let root = saved()?;
    let writer = Connection::open(root.path().join(live_wal::DATABASE))?;
    writer.execute_batch("PRAGMA journal_mode=WAL; UPDATE index_catalog_meta SET authority_contract=65535 WHERE id=1")?;
    assert!(fs::metadata(root.path().join(live_wal::LOG))?.len() > 0);
    let before = snapshot(root.path())?;
    let diagnosis = ServiceRegistry::diagnose_existing_settings(root.path());
    assert!(
        matches!(diagnosis, SettingsDiagnosis::UnsupportedFormat { .. }),
        "{diagnosis:?}"
    );
    assert_eq!(before, snapshot(root.path())?);
    Ok(())
}

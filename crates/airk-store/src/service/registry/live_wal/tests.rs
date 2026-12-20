// SPDX-License-Identifier: Apache-2.0
use super::*;

pub(super) fn fixture() -> Result<(
    tempfile::TempDir,
    super::super::super::ServiceLease,
    Incarnation,
)> {
    let directory = tempfile::tempdir()?;
    let lease = super::super::super::ServiceLease::acquire(directory.path())?;
    Ok((directory, lease, Incarnation::from_bytes([61; 16])))
}

const RETIRED_DRAINS: &str = "service_provider_drains";

#[derive(Default)]
struct RegistrySql {
    current_reads: std::sync::atomic::AtomicUsize,
    retired_accesses: std::sync::atomic::AtomicUsize,
}

use std::{
    cell::RefCell,
    sync::{Arc, atomic::Ordering},
};

thread_local! {
    static OBSERVED_SQL: RefCell<Option<Arc<RegistrySql>>> = const { RefCell::new(None) };
}

struct ObserveRegistrySql;
impl Drop for ObserveRegistrySql {
    fn drop(&mut self) {
        OBSERVED_SQL.set(None);
    }
}

pub(super) fn observe_registry_sql(connection: &Connection) -> Result<()> {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
    let Some(observed) = OBSERVED_SQL.with_borrow(Clone::clone) else {
        return Ok(());
    };
    connection.authorizer(Some(move |context: AuthContext<'_>| {
        let table = match context.action {
            AuthAction::Read { table_name, .. } => {
                if table_name == "service_meta" {
                    observed.current_reads.fetch_add(1, Ordering::Relaxed);
                }
                table_name
            }
            AuthAction::Insert { table_name }
            | AuthAction::Update { table_name, .. }
            | AuthAction::Delete { table_name }
            | AuthAction::CreateTable { table_name }
            | AuthAction::DropTable { table_name }
            | AuthAction::AlterTable { table_name, .. }
            | AuthAction::Analyze { table_name }
            | AuthAction::CreateIndex { table_name, .. }
            | AuthAction::DropIndex { table_name, .. }
            | AuthAction::CreateTrigger { table_name, .. }
            | AuthAction::DropTrigger { table_name, .. } => table_name,
            _ => return Authorization::Allow,
        };
        if table.eq_ignore_ascii_case(RETIRED_DRAINS) {
            observed.retired_accesses.fetch_add(1, Ordering::Relaxed);
        }
        Authorization::Allow
    }))?;
    Ok(())
}

fn retired_snapshot(db: &Connection) -> Result<(String, Vec<u8>)> {
    let ddl = db.query_row(
        "SELECT sql FROM sqlite_schema WHERE type='table' AND name='service_provider_drains'",
        [],
        |row| row.get(0),
    )?;
    let mut rows =
        db.prepare("SELECT id,payload,digest FROM service_provider_drains ORDER BY id")?;
    let payloads = rows
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Vec<u8>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((ddl, serde_json::to_vec(&payloads)?))
}

#[test]
fn fresh_registry_omits_retired_provider_state() -> Result<()> {
    let (control, lease, namespace) = fixture()?;
    let registry = ServiceRegistry::open_for_service(&lease, namespace)?;
    let tables: i64 = registry.connection.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name='service_provider_drains'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(tables, 0);
    assert!(!control.path().join("provider-completions").try_exists()?);
    let state = super::super::checkpoint::snapshot(control.path())?;
    assert_eq!(state.schema, 2);
    assert_eq!(state.namespace, Some(namespace));
    assert!(
        !state
            .tables
            .iter()
            .any(|table| table.name == RETIRED_DRAINS)
    );
    Ok(())
}

#[test]
fn startup_and_checkpoint_leave_retired_provider_state_untouched() -> Result<()> {
    let (control, lease, namespace) = fixture()?;
    let control = control.path();
    let original = ServiceRegistry::open_for_service(&lease, namespace)?;
    let captured: Vec<serde_json::Value> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/schema/airk-state-1/service-1.4.schema11.objects.json"
    )))?;
    let ddl = captured
        .iter()
        .find(|entry| entry["type"] == "table" && entry["name"] == RETIRED_DRAINS)
        .and_then(|entry| entry["sql"].as_str())
        .context("retained schema-11 provider table fixture missing")?;
    original.connection.execute_batch(ddl)?;
    original.connection.execute_batch(
        "INSERT INTO service_provider_drains VALUES
           ('00112233445566778899aabbccddeeff',X'FF00C3',
            '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef');",
    )?;
    let before = retired_snapshot(&original.connection)?;
    assert_eq!(before.0, ddl);
    assert_eq!(
        before.1,
        br#"[["00112233445566778899aabbccddeeff",[255,0,195],"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"]]"#,
    );
    drop(original);

    let completions = control.join("provider-completions");
    fs::create_dir(&completions)?;
    let completion = completions.join("00112233445566778899aabbccddeeff.json");
    let poisoned = b"bad predecessor completion\x00\xff\n";
    fs::write(&completion, poisoned)?;
    let operation = "01010101010101010101010101010101";
    let engine = "02".repeat(32);
    let predecessor_packet = serde_json::to_vec(&serde_json::json!({
        "schema": 1,
        "captured_unix_ms": 1,
        "operation_id": operation,
        "service_instance": namespace,
        "execution_sha256": engine,
        "candidate_execution_sha256": "03".repeat(32),
        "state": super::super::checkpoint::snapshot_for_schema(control, 1)?,
        "workers": [],
        "source": {
            "schema": 1, "operation_id": operation, "service": namespace,
            "worker": null, "process_id": null,
            "exit_boundary": "no_active_watcher_after_native_exclusion",
            "source_lease_excluded": true, "targets": [], "retained_reconciliations": []
        },
        "provider": {
            "schema": 1, "completion_basis": "native_engine_barrier",
            "provider": {
                "schema": 1, "service_instance": namespace, "approved_execution_sha256": engine,
                "provider_generation": "04040404040404040404040404040404"
            },
            "operation_id": operation, "captured_workers": [], "admitted_high_water": 0,
            "admission_closed": true, "queued_outstanding": 0, "running_outstanding": 0,
            "callback_outstanding": 0, "delivery_outstanding": 0,
            "model_references_outstanding": 0, "state": "complete"
        }
    }))?;
    let packet = control.join(format!("native-checkpoint-{operation}.json"));
    fs::write(&packet, &predecessor_packet)?;

    let observed = Arc::new(RegistrySql::default());
    assert!(OBSERVED_SQL.replace(Some(Arc::clone(&observed))).is_none());
    let scope = ObserveRegistrySql;
    let current = ServiceRegistry::open_for_service(&lease, namespace)?;
    let startup_reads = observed.current_reads.load(Ordering::Relaxed);
    assert!(startup_reads > 0, "startup did not reach the authorizer");
    assert_eq!(observed.retired_accesses.load(Ordering::Relaxed), 0);
    let checkpoint = super::super::checkpoint::snapshot(control)?;
    assert_eq!(checkpoint.schema, 2);
    assert_eq!(checkpoint.namespace, Some(namespace));
    assert!(checkpoint.complete);
    let retired = checkpoint
        .tables
        .iter()
        .find(|entry| entry.name == RETIRED_DRAINS)
        .context("checkpoint lost the retained schema commitment")?;
    assert!(retired.ephemeral_or_observation_only);
    assert_eq!(retired.rows, None);
    assert_eq!(retired.rows_digest, None);
    assert!(observed.current_reads.load(Ordering::Relaxed) > startup_reads);
    assert_eq!(observed.retired_accesses.load(Ordering::Relaxed), 0);
    assert_eq!(fs::read(&completion)?, poisoned);
    assert_eq!(fs::read(&packet)?, predecessor_packet);
    // A deliberate probe on the already observed writer proves the hook would
    // report a retired row access. This is outside startup and checkpoint.
    assert_eq!(retired_snapshot(&current.connection)?, before);
    assert!(observed.retired_accesses.load(Ordering::Relaxed) > 0);
    drop(scope);
    Ok(())
}

#[test]
fn reader_observes_committed_snapshot_while_writer_is_inside_commit() -> Result<()> {
    let (root, lease, namespace) = fixture()?;
    let mut writer = ServiceRegistry::open_for_service(&lease, namespace)?;
    let (entered, at_commit) = std::sync::mpsc::sync_channel(0);
    let (release, resume) = std::sync::mpsc::sync_channel(0);
    writer.connection.commit_hook(Some(move || {
        entered.send(()).is_err() || resume.recv_timeout(Duration::from_secs(3)).is_err()
    }))?;
    let writer = std::thread::spawn(move || -> Result<()> {
        let transaction = writer
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute("UPDATE service_meta SET revision=77 WHERE id=1", [])?;
        transaction.commit()?;
        Ok(())
    });
    at_commit.recv_timeout(Duration::from_secs(3))?;
    let during =
        ServiceRegistry::open_saved(root.path()).and_then(|mut saved| saved.list(None, None, 16));
    release.send(())?;
    writer.join().expect("registry writer panicked")?;
    assert_eq!(during?.revision, 0);
    assert_eq!(
        ServiceRegistry::open_saved(root.path())?
            .list(None, None, 16)?
            .revision,
        77
    );
    Ok(())
}

#[test]
fn upgrade_from_1_8_delete_switches_once_and_retains_saved_rows() -> Result<()> {
    let (root, lease, namespace) = fixture()?;
    let legacy = ServiceRegistry::open(root.path(), namespace)?;
    legacy
        .connection
        .execute("UPDATE service_meta SET revision=41 WHERE id=1", [])?;
    drop(legacy);
    let database = root.path().join(DATABASE);
    let delete_bytes = fs::read(&database)?;
    assert!(mode(&database)? == Mode::Delete);
    assert!(!root.path().join(LOG).exists());
    assert!(!root.path().join(SHARED).exists());
    let mut saved = ServiceRegistry::open_saved(root.path())?;
    assert_eq!(saved.list(None, None, 16)?.revision, 41);
    drop(saved);
    assert_eq!(fs::read(&database)?, delete_bytes);

    let mut first = ServiceRegistry::open_for_service(&lease, namespace)?;
    assert_eq!(first.list(None, None, 16)?.revision, 41);
    drop(first);
    let before = fs::read(&database)?;
    assert_ne!(before, delete_bytes);
    for mut registry in [
        ServiceRegistry::open_for_service(&lease, namespace)?,
        ServiceRegistry::open(root.path(), namespace)?,
        ServiceRegistry::open_saved(root.path())?,
    ] {
        let actual: String =
            registry
                .connection
                .pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        assert_eq!(actual, "wal");
        assert_eq!(registry.list(None, None, 16)?.revision, 41);
    }
    assert_eq!(fs::read(root.path().join(DATABASE))?, before);
    assert!(root.path().join(LOG).is_file() && root.path().join(SHARED).is_file());
    Ok(())
}

#[test]
fn saved_open_never_creates_missing_sidecars() -> Result<()> {
    let (root, lease, namespace) = fixture()?;
    drop(ServiceRegistry::open(root.path(), namespace)?);
    drop(ServiceRegistry::open_saved(root.path())?);
    for name in [LOG, SHARED] {
        assert!(!root.path().join(name).exists());
    }
    drop(ServiceRegistry::open_for_service(&lease, namespace)?);
    for name in [SHARED, LOG] {
        fs::remove_file(root.path().join(name))?;
        let error = ServiceRegistry::open_saved(root.path())
            .err()
            .context("accepted missing sidecar")?;
        assert!(matches!(
            error.downcast_ref(),
            Some(RegistryWalRefusal::RecoveryRequired)
        ));
        assert!(!root.path().join(name).exists());
    }
    Ok(())
}

#[test]
fn checkpoint_pressure_yields_to_pin_and_limits_growth_until_it_releases() -> Result<()> {
    let (root, lease, namespace) = fixture()?;
    let writer = ServiceRegistry::open_for_service(&lease, namespace)?;
    writer
        .connection
        .pragma_update(None, "wal_autocheckpoint", 0)?;
    writer
        .connection
        .execute("UPDATE service_meta SET revision=1", [])?;
    let saved = ServiceRegistry::open_saved(root.path())?;
    let pin = saved.connection.unchecked_transaction()?;
    assert_eq!(
        pin.query_row("SELECT revision FROM service_meta", [], |row| row
            .get::<_, i64>(0))?,
        1
    );
    enforce_growth(
        &writer.connection,
        root.path().join(LOG),
        2 * FRAME_BYTES + 32,
    )?;
    for revision in 2..=3 {
        writer
            .connection
            .execute("UPDATE service_meta SET revision=?1", [revision])?;
    }
    let full = fs::metadata(root.path().join(LOG))?.len();
    assert_eq!(full, 3 * FRAME_BYTES + 32);
    relieve_pressure_at(&writer.connection, root.path(), 1)?;
    assert_eq!(fs::metadata(root.path().join(LOG))?.len(), full);
    assert!(
        writer
            .connection
            .execute("UPDATE service_meta SET revision=4", [])
            .is_err()
    );
    assert_eq!(fs::metadata(root.path().join(LOG))?.len(), full);
    assert_eq!(
        pin.query_row("SELECT revision FROM service_meta", [], |row| row
            .get::<_, i64>(0))?,
        1
    );
    drop(pin);
    relieve_pressure_at(&writer.connection, root.path(), 1)?;
    assert_eq!(fs::metadata(root.path().join(LOG))?.len(), 0);
    writer
        .connection
        .execute("UPDATE service_meta SET revision=4", [])?;
    Ok(())
}

#[cfg(windows)]
#[test]
fn sidecar_sharing_violation_keeps_windows_code_and_guidance() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let (root, lease, namespace) = fixture()?;
    drop(ServiceRegistry::open_for_service(&lease, namespace)?);
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(root.path().join(SHARED))?;
    let error = ServiceRegistry::open_saved(root.path())
        .err()
        .context("accepted locked sidecar")?;
    let refusal = error
        .downcast_ref::<RegistryWalRefusal>()
        .context("missing typed refusal")?;
    assert_eq!(refusal.code(), "registry_wal_sharing_violation");
    assert!(refusal.to_string().contains("then retry"));
    assert!(
        error
            .chain()
            .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
            .any(|cause| cause.raw_os_error() == Some(32))
    );
    drop(held);
    assert_eq!(
        ServiceRegistry::open_saved(root.path())?.incarnation()?,
        namespace
    );
    Ok(())
}

#[test]
fn backup_keeps_committed_wal_pages_in_one_portable_delete_file() -> Result<()> {
    let (root, lease, namespace) = fixture()?;
    let writer = ServiceRegistry::open_for_service(&lease, namespace)?;
    writer
        .connection
        .execute("UPDATE service_meta SET revision=42 WHERE id=1", [])?;
    assert!(fs::metadata(root.path().join(LOG))?.len() > 0);
    let saved = ServiceRegistry::open_saved(root.path())?;
    let portable = root.path().join("portable-verify.sqlite3");
    let mut destination = Connection::open(&portable)?;
    catalog::backup::copy_snapshot(&saved.connection, &mut destination)?;
    catalog::backup::integrity(&destination)?;
    drop(destination);
    let destination = Connection::open_with_flags(&portable, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let copied: i64 =
        destination.query_row("SELECT revision FROM service_meta WHERE id=1", [], |row| {
            row.get(0)
        })?;
    assert_eq!(copied, 42);
    let mode: String = destination.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    assert_eq!(mode, "delete");
    for suffix in ["-wal", "-shm", "-journal"] {
        assert!(
            !root
                .path()
                .join(format!("portable-verify.sqlite3{suffix}"))
                .exists()
        );
    }
    // Restore the portable database into a separate already owned fixture
    // through the same snapshot API. The exported file stays immutable.
    let import_root = root.path().join("import-control");
    fs::create_dir(&import_root)?;
    drop(ServiceRegistry::open(&import_root, namespace)?);
    let import_file = import_root.join(DATABASE);
    let portable_before = fs::read(&portable)?;
    let mut imported = Connection::open(&import_file)?;
    catalog::backup::copy_snapshot(&destination, &mut imported)?;
    drop(imported);
    validate_stopped_registry_files(&import_file)?;
    assert_eq!(fs::read(portable)?, portable_before);
    let mut restored = ServiceRegistry::open_saved(&import_root)?;
    assert_eq!(restored.incarnation()?, namespace);
    assert_eq!(restored.list(None, None, 16)?.revision, 42);

    Ok(())
}

#[cfg(windows)]
#[test]
fn wal_admission_preserves_main_file_sharing_failure() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let (root, lease, namespace) = fixture()?;
    drop(ServiceRegistry::open(root.path(), namespace)?);
    let main = root.path().join(DATABASE);
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&main)?;
    let error = ServiceRegistry::open_for_service(&lease, namespace)
        .err()
        .context("admitted a registry whose main file is held")?;
    assert!(matches!(
        error.downcast_ref::<RegistryWalRefusal>(),
        Some(RegistryWalRefusal::SharingViolation)
    ));
    assert!(
        error
            .chain()
            .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
            .any(|cause| cause.raw_os_error() == Some(32))
    );
    drop(held);
    assert!(mode(&main)? == Mode::Delete);
    assert!(!root.path().join(LOG).exists());
    assert!(!root.path().join(SHARED).exists());
    drop(ServiceRegistry::open_for_service(&lease, namespace)?);
    Ok(())
}

#[test]
fn stopped_recovery_refuses_orphaned_wal_and_shared_index_without_writing() -> Result<()> {
    for names in [&[LOG][..], &[SHARED], &[LOG, SHARED]] {
        let (root, lease, namespace) = fixture()?;
        drop(ServiceRegistry::open(root.path(), namespace)?);
        fs::remove_file(root.path().join(DATABASE))?;
        for &name in names {
            fs::write(root.path().join(name), name.as_bytes())?;
        }
        for result in [
            ServiceRegistry::has_live_wal(root.path()).map(|_| ()),
            ServiceRegistry::recover_wal_after_stop(&lease),
            ServiceRegistry::recover_existing_after_stop(&lease, namespace),
        ] {
            let error = result.expect_err("accepted sidecars without their database");
            assert!(matches!(
                error.downcast_ref::<RegistryWalRefusal>(),
                Some(RegistryWalRefusal::RecoveryRequired)
            ));
        }
        assert!(!root.path().join(DATABASE).exists());
        for &name in names {
            assert_eq!(fs::read(root.path().join(name))?, name.as_bytes());
        }
    }
    let (root, lease, _) = fixture()?;
    assert!(!ServiceRegistry::has_live_wal(root.path())?);
    ServiceRegistry::recover_wal_after_stop(&lease)
}

#[test]
fn pressure_checks_refuse_an_aliased_wal_even_below_the_limit() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let wal = directory.path().join(LOG);
    let alias = directory.path().join("alias");
    fs::write(&wal, b"fixture WAL")?;
    fs::hard_link(&wal, &alias)?;
    let db = Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE proof (value INTEGER);")?;
    enforce_growth(&db, wal.clone(), WRITE_LIMIT)?;
    assert!(db.execute("INSERT INTO proof VALUES (1)", []).is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM proof", [], |row| row.get::<_, i64>(0))?,
        0
    );
    assert!(relieve_pressure(&db, directory.path()).is_err());
    assert_eq!(fs::read(&wal)?, b"fixture WAL");

    fs::remove_file(alias)?;
    db.execute("INSERT INTO proof VALUES (2)", [])?;
    relieve_pressure(&db, directory.path())?;
    Ok(())
}

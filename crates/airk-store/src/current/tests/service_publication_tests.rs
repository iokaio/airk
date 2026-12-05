// SPDX-License-Identifier: Apache-2.0
use super::*;

fn service_fixture() -> Result<Fixture> {
    let fixture = Fixture::empty_namespace("collections-1.4")?;
    let writer = fixture.store.lock()?;
    fixture
        .store
        .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)?
        .initialize(fixture.head.clone())?;
    drop(writer);
    Ok(fixture)
}

#[test]
fn service_build_snapshot_outlives_query_deadline_only_under_its_writer() -> Result<()> {
    use plain_writer::{PlainPublication, PlainResource};

    let fixture = Fixture::empty_namespace("collections-1.4")?;
    plain_tests::initialize(&fixture.store, &fixture.scope)?;
    let writer = fixture.store.lock()?;
    let mut publish = fixture.store.plain_writer(&writer)?;
    let publication = |body: &[u8]| PlainPublication {
        changes: vec![],
        resources: vec![PlainResource {
            key: "scan-work".into(),
            body: Some(body.to_vec()),
        }],
        configuration: None,
        recount: false,
    };
    let initial = publish
        .publish(publication(b"captured build evidence"))?
        .token;
    let mut query = fixture.store.current_read(&fixture.scope)?;
    let mut build = fixture.store.current_build_read(&fixture.scope, &writer)?;
    for read in [&mut query, &mut build] {
        std::sync::Arc::get_mut(read)
            .context("fixture reader unexpectedly shared")?
            .elapse_for_test(Duration::from_secs(121));
    }

    assert!(query.token().unwrap_err().is::<CurrentRequestExpired>());
    assert_eq!(build.token()?, initial);
    assert_eq!(
        build.resource(&fixture.store, "scan-work")?.as_deref(),
        Some(b"captured build evidence".as_slice())
    );

    let next = publish
        .publish(publication(b"new published evidence"))?
        .token;
    assert_ne!(next, initial);
    assert_eq!(
        build.resource(&fixture.store, "scan-work")?.as_deref(),
        Some(b"captured build evidence".as_slice())
    );
    let current = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(current.token()?, next);
    assert_eq!(
        current.resource(&fixture.store, "scan-work")?.as_deref(),
        Some(b"new published evidence".as_slice())
    );
    drop(publish);
    drop(writer);
    assert!(
        build
            .token()
            .unwrap_err()
            .to_string()
            .contains("writer has been released")
    );
    assert_eq!(current.token()?, next);

    let foreign = Fixture::empty_namespace("collections-1.4")?;
    let foreign_writer = foreign.store.lock()?;
    assert!(
        fixture
            .store
            .current_build_read(&fixture.scope, &foreign_writer)
            .is_err()
    );
    Ok(())
}

#[test]
fn existing_native_head_preserves_legacy_wal_allowance_and_main_publication() -> Result<()> {
    use std::io::Read;
    fn hash(path: &std::path::Path) -> Result<Vec<u8>> {
        let mut file = fs::File::open(path)?;
        let mut sha = Sha256::new();
        let mut chunk = [0u8; 65536];
        loop {
            let size = file.read(&mut chunk)?;
            if size == 0 {
                break;
            }
            sha.update(&chunk[..size]);
        }
        Ok(sha.finalize().to_vec())
    }
    let fixture = service_fixture()?;
    let capacity = 128 << 20;
    {
        let writer = fixture.store.lock()?;
        fixture
            .store
            .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)?
            .grow_capacity(capacity)?;
        let binding = crate::quota::CurrentGrantScope {
            collection: fixture.scope.collection.clone(),
            incarnation: fixture.scope.incarnation,
            transaction: wal::id(&fixture.scope),
        };
        fixture
            .quota
            .current_grant(&writer, &binding)?
            .context("actual WAL grant missing")?
            .resize(&writer, wal::legacy_total(capacity)?)?;
    }
    let expected = fixture.head.token()?;
    let path = fixture.store.directory().join("current.sqlite3");
    let wal_path = fixture.store.directory().join("current.sqlite3-wal");
    let owner_path = fixture.store.directory().join(database::OWNER_FILE);
    let before = (hash(&path)?, hash(&wal_path)?, fs::read(&owner_path)?);
    let exclusion = fixture.store.existing_writer_exclusion()?;
    assert_eq!(
        fixture.store.existing_settled_head(&exclusion)?.token()?,
        expected
    );
    assert_eq!(
        (hash(&path)?, hash(&wal_path)?, fs::read(&owner_path)?),
        before
    );
    assert!(!fixture.store.directory().join("writer.lock").exists());
    let shm = fixture.store.directory().join("current.sqlite3-shm");
    assert!(
        shm.is_file(),
        "ordinary admitted SHM bookkeeping is permitted"
    );
    let alias = fixture._directory.path().join("unapproved-shm-alias");
    fs::hard_link(&shm, &alias)?;
    assert!(
        fixture.store.existing_settled_head(&exclusion).is_err(),
        "existing bounded path must retain standard sidecar alias refusal"
    );
    fs::remove_file(alias)?;
    assert_eq!(
        fixture.store.existing_settled_head(&exclusion)?.token()?,
        expected
    );
    Ok(())
}

#[test]
fn existing_native_allowance_does_not_recreate_missing_ledger_owner() -> Result<()> {
    let fixture = service_fixture()?;
    let lock = fixture.quota.root().join(".quota-1.4/ledger.lock");
    fs::remove_file(&lock)?;
    let exclusion = fixture.store.existing_writer_exclusion()?;
    assert!(fixture.store.existing_settled_head(&exclusion).is_err());
    assert!(!lock.exists());
    Ok(())
}

// ---- S3: retained airk-state/1 current.sqlite3 schema (compare-only) ----
const S3_CURRENT_FIXTURES: &[(&str, &str, &str)] = &[
    (
        "current.service",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/schema/airk-state-1/current.service.objects.json"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/schema/airk-state-1/current.service.meta.json"
        )),
    ),
    (
        "current.standalone",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/schema/airk-state-1/current.standalone.objects.json"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/schema/airk-state-1/current.standalone.meta.json"
        )),
    ),
];

fn s3_fixture(
    table: &[(&str, &str, &str)],
    label: &str,
) -> anyhow::Result<(serde_json::Value, serde_json::Value)> {
    use anyhow::Context as _;
    let (_, objects, meta) = table
        .iter()
        .find(|(name, _, _)| *name == label)
        .with_context(|| format!("retained schema fixture {label} is not listed"))?;
    Ok((serde_json::from_str(objects)?, serde_json::from_str(meta)?))
}

/// Same rendering as scripts/dev/s3_capture_schema.py: rows sorted by
/// (type, name, tbl_name), CRLF -> LF in sql only, rootpage omitted.
fn s3_observed(
    connection: &rusqlite::Connection,
) -> anyhow::Result<(serde_json::Value, serde_json::Value)> {
    let mut statement = connection.prepare("SELECT type,name,tbl_name,sql FROM sqlite_master")?;
    let mut rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.sort_by(|a, b| (&a.0, &a.1, &a.2).cmp(&(&b.0, &b.1, &b.2)));
    let objects = rows
        .into_iter()
        .map(|(kind, name, table, sql)| {
            serde_json::json!({
                "type": kind,
                "name": name,
                "tbl_name": table,
                "sql": sql.map(|sql| sql.replace("\r\n", "\n")),
            })
        })
        .collect();
    let meta = serde_json::json!({
        "user_version": connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
        "application_id": connection.pragma_query_value(None, "application_id", |row| row.get::<_, i64>(0))?,
    });
    Ok((serde_json::Value::Array(objects), meta))
}

fn s3_assert(
    table: &[(&str, &str, &str)],
    connection: &rusqlite::Connection,
    label: &str,
) -> anyhow::Result<()> {
    let (objects, meta) = s3_fixture(table, label)?;
    let observed = s3_observed(connection)?;
    assert_eq!(
        observed.0, objects,
        "{label}: sqlite_master differs from the retained 1.8.16 fixture"
    );
    assert_eq!(
        observed.1, meta,
        "{label}: user_version/application_id differ from the retained 1.8.16 fixture"
    );
    Ok(())
}

#[test]
fn current_initialization_reproduces_retained_airk_state_1_current_schema() -> Result<()> {
    let service = service_fixture()?;
    let standalone = Fixture::new()?;
    for (label, fixture) in [
        ("current.service", &service),
        ("current.standalone", &standalone),
    ] {
        let path = fixture.store.directory().join("current.sqlite3");
        // The canonical reader handles the service WAL VFS and version checks.
        let connection = crate::current::database::open_reader(&path)?;
        s3_assert(S3_CURRENT_FIXTURES, &connection, label)?;
    }
    Ok(())
}

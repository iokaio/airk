// SPDX-License-Identifier: Apache-2.0
//! Real producer replay, custody and cross-root funding boundaries.
use super::*;

#[test]
fn clean_break_storage_empty_namespace_requires_actual_empty_saved_registry_and_exact_namespace()
-> Result<()> {
    let temporary = tempfile::tempdir()?;
    let control = temporary.path().canonicalize()?.join("control");
    fs::create_dir(&control)?;
    let namespace = Incarnation::from_bytes([111; 16]);
    let service = ServiceLease::acquire(&control)?;
    drop(ServiceRegistry::open(&control, namespace)?);
    let database = control.join("service-1.4.sqlite3");
    let before = fs::read(&database)?;
    assert!(
        CleanBreakNamespaceOwner::acquire(&service, Incarnation::from_bytes([112; 16]), &[])
            .is_err()
    );
    assert!(!control.join("source-watch-1.4.lock").exists());
    assert!(!control.join("embedding-1.4.lock").exists());
    let owner = CleanBreakNamespaceOwner::acquire(&service, namespace, &[])?;
    assert!(
        owner.registrations().is_empty() && owner.roots.is_empty() && owner.projects.is_empty()
    );
    drop(owner);
    assert_eq!(fs::read(&database)?, before);

    let fixture = Fixture::new()?;
    let before = fs::read(fixture.data.join(OWNER))?;
    assert!(CleanBreakNamespaceOwner::acquire(&fixture.service, fixture.namespace, &[]).is_err());
    assert!(
        CleanBreakNamespaceOwner::acquire(
            &fixture.service,
            fixture.namespace,
            &fixture.registrations[..1]
        )
        .is_err()
    );
    assert_eq!(fs::read(fixture.data.join(OWNER))?, before);
    fixture.preserved()
}

#[test]
fn clean_break_storage_missing_root_without_admitted_receipt_is_not_success() -> Result<()> {
    let fixture = Fixture::new()?;
    let displaced = fixture.data.parent().unwrap().join("externally-moved-data");
    fs::rename(&fixture.data, &displaced)?;
    assert!(
        validate_clean_break_storage(
            &fixture.data,
            fixture.service.root(),
            fixture.namespace,
            &fixture.registrations
        )
        .is_err()
    );
    assert!(
        retire_clean_break_storage_turn(
            &fixture.data,
            &fixture.service,
            fixture.namespace,
            &fixture.registrations
        )
        .is_err()
    );
    assert!(displaced.join(OWNER).is_file());
    fixture.preserved()
}

#[test]
fn clean_break_storage_requires_existing_lifecycle_without_creating_a_replacement() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.purge()?;
    let lifecycle = fixture.data.join(".lifecycle-1.4.lock");
    fs::remove_file(&lifecycle)?;
    assert!(
        validate_clean_break_storage(
            &fixture.data,
            fixture.service.root(),
            fixture.namespace,
            &fixture.registrations
        )
        .is_err()
    );
    assert!(
        retire_clean_break_storage_turn(
            &fixture.data,
            &fixture.service,
            fixture.namespace,
            &fixture.registrations
        )
        .is_err()
    );
    assert!(!lifecycle.exists());
    assert!(fixture.data.join(OWNER).is_file());
    fixture.preserved()
}

#[test]
fn clean_break_storage_exact_receipt_resumes_a_pair_split_at_the_64_file_boundary() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.purge()?;
    let quota = Quota::open_service(&fixture.data)?;
    let mut reservations = Vec::new();
    for _ in 0..33 {
        reservations.push(quota.reserve_root(4096)?);
    }
    // A real failed destructor leaves the producer's exact row/lease pair after
    // process custody closes. No row bytes, publication or ownership is invented.
    let ledger = OpenOptions::new()
        .read(true)
        .write(true)
        .open(fixture.data.join(".quota-1.4/ledger.lock"))?;
    ledger.try_lock()?;
    crate::quota::with_lock_admission(
        std::time::Duration::from_millis(1),
        || Ok(()),
        |_| {},
        || {
            drop(reservations);
            Ok(())
        },
    )?;
    drop(ledger);
    let records = fixture.data.join(".quota-1.4/reservations");
    assert_eq!(fs::read_dir(&records)?.count(), 66);
    assert!(!retire_clean_break_storage_turn(
        &fixture.data,
        &fixture.service,
        fixture.namespace,
        &fixture.registrations
    )?);
    let remaining = fs::read_dir(&records)?.collect::<std::io::Result<Vec<_>>>()?;
    assert!(
        remaining.iter().any(|entry| entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "lease")
            && !entry.path().with_extension("").exists()),
        "64-file turn must exercise an interrupted row/lease pair"
    );
    validate_clean_break_storage(
        &fixture.data,
        fixture.service.root(),
        fixture.namespace,
        &fixture.registrations,
    )?;
    fixture.finish()?;
    fixture.preserved()
}

#[test]
fn clean_break_storage_read_census_resumes_after_owner_unlink_before_root_unlink() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.purge()?;
    assert!(
        retire_with_hook(
            &fixture.data,
            &fixture.service,
            fixture.namespace,
            &fixture.registrations,
            |effect| {
                if effect && !fixture.data.join(OWNER).exists() {
                    anyhow::bail!("interrupted after original owner unlink")
                }
                Ok(())
            }
        )
        .is_err()
    );
    assert!(fixture.data.is_dir());
    assert!(!fixture.data.join(OWNER).exists());
    assert!(fixture.data.join(".lifecycle-1.4.lock").is_file());
    validate_clean_break_storage(
        &fixture.data,
        fixture.service.root(),
        fixture.namespace,
        &fixture.registrations,
    )?;
    fixture.finish()?;
    validate_clean_break_storage(
        &fixture.data,
        fixture.service.root(),
        fixture.namespace,
        &fixture.registrations,
    )?;
    fixture.preserved()
}

#[test]
fn clean_break_storage_marker_rejects_changed_known_metadata_bytes_readonly() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.purge()?;
    assert!(
        retire_with_hook(
            &fixture.data,
            &fixture.service,
            fixture.namespace,
            &fixture.registrations,
            |_| anyhow::bail!("interrupted after durable roster")
        )
        .is_err()
    );
    fs::write(fixture.data.join(OWNER), b"changed retained owner bytes")?;
    assert!(
        validate_clean_break_storage(
            &fixture.data,
            fixture.service.root(),
            fixture.namespace,
            &fixture.registrations
        )
        .is_err()
    );
    assert!(
        retire_clean_break_storage_turn(
            &fixture.data,
            &fixture.service,
            fixture.namespace,
            &fixture.registrations
        )
        .is_err()
    );
    assert_eq!(
        fs::read(fixture.data.join(OWNER))?,
        b"changed retained owner bytes"
    );
    fixture.preserved()
}

#[test]
fn clean_break_storage_pre_admission_budget_observation_refuses_aggregate_and_encoding_overflow()
-> Result<()> {
    let fixture = Fixture::new()?;
    let (mut observation, _) = capture_retirement(
        &fixture.data,
        fixture.service.root(),
        fixture.namespace,
        &fixture.registrations,
        false,
        false,
    )?;
    prospective_budget(&observation, &fixture.data, &fixture.registrations)?;
    // Pure sizing projections are not native identities or deletion authority.
    // Exercise aggregate/encoding decisions cheaply without creating thousands
    // of roots or publishing a synthetic retirement receipt.
    let base = observation.files.len();
    for index in 0..2000 {
        observation.files.push(RetiredFile {
            path: vec![
                ".quota-1.4".into(),
                "reservations".into(),
                format!("r-{index:04}{}", "x".repeat(120)),
            ],
            identity: (0, 0),
            bytes: 0,
            digest: Sha256Digest::from_bytes([0; 32]),
            lock: false,
        });
    }
    assert!(observation.files.len() + observation.directories.len() < MAX_FILES);
    assert!(serde_json::to_vec(&observation)?.len() as u64 > MAX_RECEIPT);
    assert!(prospective_budget(&observation, &fixture.data, &fixture.registrations).is_err());
    observation.files.truncate(base);
    while observation.files.len() + observation.directories.len() <= MAX_FILES {
        observation.files.push(RetiredFile {
            path: vec![format!("budget-{}", observation.files.len())],
            identity: (0, 0),
            bytes: 0,
            digest: Sha256Digest::from_bytes([0; 32]),
            lock: false,
        });
    }
    assert!(prospective_budget(&observation, &fixture.data, &fixture.registrations).is_err());
    assert!(
        !fixture
            .service
            .root()
            .join(marker(&fixture.data, fixture.namespace)?)
            .exists()
    );
    validate_clean_break_storage(
        &fixture.data,
        fixture.service.root(),
        fixture.namespace,
        &fixture.registrations,
    )?;
    fixture.preserved()
}

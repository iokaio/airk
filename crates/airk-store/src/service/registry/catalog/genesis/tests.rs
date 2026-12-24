// SPDX-License-Identifier: Apache-2.0
use super::*;

fn identity() -> (Sha256Digest, Incarnation) {
    (
        Sha256Digest::from_bytes([117; 32]),
        Incarnation::from_bytes([118; 16]),
    )
}

fn begin(root: &Path) -> Result<CatalogGenesis> {
    let (installer, operation) = identity();
    CatalogGenesis::begin(ServiceLease::acquire(root)?, installer, operation)
}

/// Fresh setup writes the inactive schema-15 catalog with authority contract 1
/// in one step, takes no backup, and resumes exactly.
#[test]
fn fresh_genesis_writes_the_inactive_catalog_and_resumes_exactly() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut genesis = begin(root.path())?;
    let admitted = genesis.receipt()?;
    assert_eq!(admitted.stage, GenesisStage::Admitted);
    assert_eq!(admitted.schema, 4);
    assert!(super::super::super::ServiceRegistry::open_saved(root.path()).is_err());
    let names = |root: &Path| -> Result<Vec<String>> {
        let mut names = fs::read_dir(root)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    };
    let before = names(root.path())?;
    let result = genesis.initialize()?;
    assert_eq!(result.stage, GenesisStage::Initialized);
    assert_eq!(names(root.path())?, before, "no backup or other file");
    let read = registry(&result.root, false)?;
    let state = super::super::state(&read)?;
    assert!(!state.activated && !state.accepted_new_writes);
    assert_eq!((state.authority_contract, state.policy_contract), (1, 0));
    assert_eq!(state.revision.get(), 2);
    assert_eq!(state.origin_digest, result.data_digest);
    drop(read);
    let lease = genesis.into_service_lease();
    assert!(ServiceLease::acquire(root.path()).is_err());
    let (installer, operation) = identity();
    let mut resumed = CatalogGenesis::begin(lease, installer, operation)?;
    assert_eq!(resumed.initialize()?.stage, GenesisStage::Initialized);
    assert!(super::super::super::ServiceRegistry::open_saved(root.path()).is_err());
    Ok(())
}

#[test]
fn populated_history_or_changed_singletons_refuse_genesis_without_writing() -> Result<()> {
    for sql in [
        "UPDATE service_meta SET request_epoch=1",
        "UPDATE service_meta SET revision=1",
        "UPDATE service_lifecycle_state SET stopped=1",
        "UPDATE service_lifecycle_state SET keep_running=0",
        "UPDATE service_lifecycle_state SET instance='00112233445566778899aabbccddeeff'",
        "INSERT INTO service_installed_locations VALUES('cache','/fictional/cache')",
        "UPDATE agent_availability_fence SET revision=2",
        "INSERT INTO service_private_paths VALUES('/fictional/existing-private-path')",
        "INSERT INTO service_recovery_budget VALUES('helper','0000000000000000000000000000000000000000000000000000000000000000',0,0,0,0)",
        "INSERT INTO service_lifecycle(id,request,phase) VALUES('old',X'7b7d','complete'); DELETE FROM service_lifecycle",
    ] {
        let root = tempfile::tempdir()?;
        let existing = super::super::super::ServiceRegistry::open(root.path(), identity().1)?;
        existing.connection.execute_batch(sql)?;
        drop(existing);
        let before = fs::read(root.path().join(DATABASE))?;
        let owner = fs::read(root.path().join("service-1.4.owner.json"))?;
        assert!(begin(root.path()).is_err(), "must refuse {sql}");
        assert_eq!(fs::read(root.path().join(DATABASE))?, before);
        assert_eq!(fs::read(root.path().join("service-1.4.owner.json"))?, owner);
        assert!(pending(root.path())?.is_none());
    }
    Ok(())
}

#[test]
fn unexplained_fences_and_missing_owned_database_refuse() -> Result<()> {
    let root = tempfile::tempdir()?;
    drop(super::super::super::ServiceRegistry::open(
        root.path(),
        identity().1,
    )?);
    let canonical = root.path().canonicalize()?;
    let mut owner = super::super::super::owner_record(&canonical, true, identity().1)?;
    owner.catalog_upgrade = Some(Incarnation::from_bytes([119; 16]));
    owner.complete(&canonical)?;
    assert!(begin(root.path()).is_err());
    assert!(pending(root.path())?.is_none());

    let missing = tempfile::tempdir()?;
    drop(super::super::super::ServiceRegistry::open(
        missing.path(),
        identity().1,
    )?);
    fs::remove_file(missing.path().join(DATABASE))?;
    let owner = fs::read(missing.path().join("service-1.4.owner.json"))?;
    assert!(begin(missing.path()).is_err());
    assert!(!missing.path().join(DATABASE).exists());
    assert_eq!(
        fs::read(missing.path().join("service-1.4.owner.json"))?,
        owner
    );
    Ok(())
}

/// A receipt of an earlier genesis, including one that recorded a backup, is
/// refused, and nothing is rewritten.
#[test]
fn an_earlier_genesis_receipt_refuses_without_rewriting_it() -> Result<()> {
    for schema in [1, 2, 3] {
        let root = tempfile::tempdir()?;
        let genesis = begin(root.path())?;
        let receipt = genesis.receipt()?;
        drop(genesis);
        let mut earlier = serde_json::to_value(&receipt)?;
        earlier["schema"] = schema.into();
        earlier["stage"] = "backed_up".into();
        earlier["backups"] = serde_json::json!([]);
        let path = receipt.root.join(INTENT);
        let original = serde_json::to_vec(&earlier)?;
        fs::write(&path, &original)?;
        let database = fs::read(receipt.root.join(DATABASE))?;
        assert!(begin(root.path()).is_err(), "schema {schema}");
        assert_eq!(fs::read(&path)?, original);
        assert_eq!(fs::read(receipt.root.join(DATABASE))?, database);
    }
    Ok(())
}

/// The row digest reads every table except the metadata row that admission
/// adds, so a changed row anywhere changes it.
#[test]
fn the_row_digest_covers_availability_groups_and_installed_locations() -> Result<()> {
    let root = tempfile::tempdir()?;
    let registry = super::super::super::ServiceRegistry::open(root.path(), identity().1)?;
    let db = &registry.connection;
    let mut seen = vec![registry_rows::data_digest(db)?];
    for sql in [
        "UPDATE service_meta SET revision=1",
        "UPDATE agent_availability_fence SET revision=2",
        "INSERT INTO service_installed_locations VALUES('logs','/fictional/logs')",
        "INSERT INTO query_projects VALUES('prj_00112233445566778899aabbccddeeff','Group',1,1,1)",
    ] {
        db.execute_batch(sql)?;
        let next = registry_rows::data_digest(db)?;
        assert!(!seen.contains(&next), "{sql}");
        seen.push(next);
    }
    super::super::fixture::admit(db, false, 0)?;
    assert_eq!(seen.last(), Some(&registry_rows::data_digest(db)?));
    Ok(())
}

#[test]
fn interrupted_admission_and_post_commit_receipt_gap_resume_exactly() -> Result<()> {
    let root = tempfile::tempdir()?;
    let genesis = begin(root.path())?;
    let admitted = genesis.receipt()?;
    drop(genesis);
    // The only allowed unfenced intent is the exact still-empty Admitted gap.
    let mut owner = super::super::super::owner_record(&admitted.root, true, admitted.namespace)?;
    owner.catalog_upgrade = None;
    owner.complete(&admitted.root)?;
    let mut genesis = begin(root.path())?;
    let failure = genesis.initialize_at(|_, stage| {
        ensure!(
            stage != "after_commit",
            "simulated interruption before receipt publication"
        );
        Ok(())
    });
    assert!(failure.is_err());
    assert_eq!(genesis.receipt()?.stage, GenesisStage::Admitted);
    drop(genesis);
    let mut resumed = begin(root.path())?;
    assert_eq!(resumed.initialize()?.stage, GenesisStage::Initialized);
    Ok(())
}

// Only invoked with a unique owned fixture root by the interruption test below.
// Exiting deliberately skips Rust/SQLite cleanup and leaves a real hot journal.
#[test]
fn genesis_crash_fixture_child() -> Result<()> {
    let Some(root) = std::env::var_os("AIRK_GENESIS_CRASH_FIXTURE") else {
        return Ok(());
    };
    let mut genesis = begin(Path::new(&root))?;
    genesis.initialize_at(|connection, stage| {
        if stage == "before_commit" {
            connection.cache_flush()?;
            std::process::exit(73);
        }
        Ok(())
    })?;
    anyhow::bail!("genesis did not reach crash checkpoint")
}

#[test]
fn own_hot_journal_requires_exact_intent_and_all_process_exclusion() -> Result<()> {
    let root = tempfile::tempdir()?;
    drop(begin(root.path())?);
    let output = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "service::registry::catalog::genesis::tests::genesis_crash_fixture_child",
            "--nocapture",
        ])
        .env("AIRK_GENESIS_CRASH_FIXTURE", root.path())
        .output()?;
    ensure!(
        output.status.code() == Some(73),
        "genesis crash fixture: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let journal = root.path().join(format!("{DATABASE}-journal"));
    let before = fs::read(&journal)?;
    assert!(before.len() > 512);
    let database = fs::read(root.path().join(DATABASE))?;
    let original_intent = fs::read(root.path().join(INTENT))?;
    let (installer, operation) = identity();
    assert!(
        CatalogGenesis::begin(
            ServiceLease::acquire(root.path())?,
            Sha256Digest::from_bytes([120; 32]),
            operation
        )
        .is_err()
    );
    assert_eq!(fs::read(&journal)?, before);
    assert_eq!(fs::read(root.path().join(DATABASE))?, database);
    let worker = ProjectLease::acquire(root.path(), Sha256Digest::from_bytes([121; 32]))?;
    assert!(begin(root.path()).is_err());
    assert_eq!(fs::read(&journal)?, before);
    drop(worker);

    let mut invalid = pending(root.path())?.unwrap();
    invalid.stage = GenesisStage::Initialized;
    persist(&invalid, false)?;
    assert!(begin(root.path()).is_err());
    assert_eq!(fs::read(&journal)?, before);
    fs::write(root.path().join(INTENT), &original_intent)?;

    let canonical = root.path().canonicalize()?;
    let original_owner = fs::read(canonical.join("service-1.4.owner.json"))?;
    let mut owner = super::super::super::owner_record(&canonical, true, operation)?;
    owner.catalog_upgrade = Some(Incarnation::from_bytes([122; 16]));
    owner.complete(&canonical)?;
    assert!(begin(root.path()).is_err());
    assert_eq!(fs::read(&journal)?, before);
    fs::write(canonical.join("service-1.4.owner.json"), original_owner)?;

    let mut resumed =
        CatalogGenesis::begin(ServiceLease::acquire(root.path())?, installer, operation)?;
    assert_eq!(resumed.initialize()?.stage, GenesisStage::Initialized);
    assert!(!journal.exists());
    Ok(())
}

#[test]
fn unexplained_journal_refuses_before_initial_admission() -> Result<()> {
    let root = tempfile::tempdir()?;
    drop(super::super::super::ServiceRegistry::open(
        root.path(),
        identity().1,
    )?);
    let journal = root.path().join(format!("{DATABASE}-journal"));
    fs::write(&journal, b"not an admitted migration journal")?;
    let before = fs::read(root.path().join(DATABASE))?;
    assert!(begin(root.path()).is_err());
    assert_eq!(fs::read(&journal)?, b"not an admitted migration journal");
    assert_eq!(fs::read(root.path().join(DATABASE))?, before);
    assert!(pending(root.path())?.is_none());
    Ok(())
}

struct ReadyProducer {
    root: PathBuf,
    operation: Incarnation,
}

impl activation::AuthorityV1ReadinessProducer for ReadyProducer {
    fn required_predecessor_identities(&self) -> Result<Vec<Sha256Digest>> {
        Ok(Vec::new())
    }
    fn qualify(
        &self,
        expected: &activation::AuthorityV1CandidateObservation,
    ) -> Result<activation::AuthorityV1NativeQualification> {
        Ok(activation::AuthorityV1NativeQualification {
            candidate: observe_authority_v1(&self.root, self.operation, expected.nonce)?,
            predecessor_refusals: Vec::new(),
        })
    }
}

fn settled(root: &Path) -> Result<super::super::super::ServiceRegistry> {
    let mut genesis = begin(root)?;
    let receipt = genesis.receipt()?;
    genesis.initialize()?;
    genesis.record_authority_v1_readiness(
        Incarnation::from_bytes([119; 16]),
        &ReadyProducer {
            root: receipt.root.clone(),
            operation: receipt.operation,
        },
    )?;
    assert_eq!(genesis.settle_authority_v1()?.stage, GenesisStage::Settled);
    drop(genesis);
    super::super::super::ServiceRegistry::open(root, receipt.namespace)
}

/// Genesis and the first policy write change rows only. The physical layout of
/// a new registry is the only one.
#[test]
fn genesis_and_the_first_policy_write_keep_the_one_layout() -> Result<()> {
    let plain = tempfile::tempdir()?;
    let plain = super::super::super::ServiceRegistry::open(plain.path(), identity().1)?;
    let expected = super::super::schema_digest(&plain.connection)?;
    let root = tempfile::tempdir()?;
    let mut saved = settled(root.path())?;
    assert_eq!(super::super::schema_digest(&saved.connection)?, expected);
    let tx = saved.connection.transaction()?;
    super::super::record_policy_contract(&tx)?;
    tx.commit()?;
    assert_eq!(super::super::schema_digest(&saved.connection)?, expected);
    let state = super::super::state(&saved.connection)?;
    assert_eq!(
        (
            state.schema,
            state.authority_contract,
            state.policy_contract
        ),
        (15, 1, 1)
    );
    super::super::validate_existing(&saved.connection)?;
    Ok(())
}

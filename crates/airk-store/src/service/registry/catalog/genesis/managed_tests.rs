// SPDX-License-Identifier: Apache-2.0
//! Actual Store metadata/lease tests; these do not qualify a native executable.
use super::*;
use crate::service::registry::{
    ServiceRegistry,
    live_wal::{LOG, SHARED},
};

fn origin(base: &Path) -> ManagedGenesisOrigin {
    let id = Incarnation::from_bytes([123; 16]);
    let digest = Sha256Digest::from_bytes([124; 32]);
    ManagedGenesisOrigin {
        schema: 1,
        install: base.join("install"),
        state: base.join("state"),
        control: base.join("state/control"),
        operation: id,
        namespace: id,
        policy_sha256: digest,
        policy_version: "1.8.8".into(),
        policy_verification_basis: "organization_digest".into(),
        policy_lifecycle: "user_on_demand".into(),
        source: base.join("provider"),
        runtime_sha256: digest,
        main_sha256: digest,
        helper_sha256: Some(digest),
        installer_identity: digest,
    }
}

#[test]
fn managed_origin_preserves_legacy_bytes_and_requires_exact_executable_shape() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let legacy = origin(&temporary.path().canonicalize()?);
    legacy.validate()?;
    let fields = serde_json::to_value(&legacy)?;
    assert!(fields["helper_sha256"].is_string());
    // Frozen original field order and non-optional helper encoding. Existing
    // schema-1 journal fingerprints must not change when read by this version.
    let names = [
        "schema",
        "install",
        "state",
        "control",
        "operation",
        "namespace",
        "policy_sha256",
        "policy_version",
        "policy_verification_basis",
        "policy_lifecycle",
        "source",
        "runtime_sha256",
        "main_sha256",
        "helper_sha256",
        "installer_identity",
    ];
    let bytes = format!(
        "{{{}}}",
        names
            .iter()
            .map(|name| format!("\"{name}\":{}", fields[*name]))
            .collect::<Vec<_>>()
            .join(",")
    )
    .into_bytes();
    assert_eq!(serde_json::to_vec(&legacy)?, bytes);
    assert_eq!(
        legacy.digest()?,
        airk_core::identity::framed_digest(b"airk/managed-genesis-origin/1", &[&bytes])
    );
    let decoded: ManagedGenesisOrigin = serde_json::from_slice(&bytes)?;
    assert_eq!(decoded, legacy);
    let mut modern = legacy.clone();
    modern.schema = 2;
    assert!(modern.validate().is_err());
    modern.helper_sha256 = None;
    modern.validate()?;
    assert!(
        serde_json::to_value(&modern)?
            .get("helper_sha256")
            .is_none()
    );
    assert_ne!(modern.digest()?, legacy.digest()?);
    let mut changed = modern.clone();
    changed.main_sha256 = Sha256Digest::from_bytes([126; 32]);
    assert_ne!(changed.digest()?, modern.digest()?);
    modern.schema = 1;
    assert!(modern.validate().is_err());
    modern.schema = 3;
    assert!(modern.validate().is_err());
    Ok(())
}

fn existing_owned_control(origin: &ManagedGenesisOrigin) -> Result<()> {
    // Store's ServiceLease deliberately does not create its runtime directory;
    // the native adapter owns that precondition. These are fresh fixture dirs.
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&origin.control)?;
    }
    #[cfg(not(unix))]
    fs::create_dir_all(&origin.control)?;
    Ok(())
}

#[test]
fn managed_origin_uses_real_genesis_and_is_bound_in_native_candidate_observation() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let base = temporary.path().canonicalize()?;
    let origin = origin(&base);
    existing_owned_control(&origin)?;
    let mut owner =
        CatalogGenesis::begin_managed(ServiceLease::acquire(&origin.control)?, &origin)?;
    let receipt = owner.receipt()?;
    assert_eq!(receipt.namespace, origin.namespace);
    assert_eq!(receipt.coordinator_origin.as_ref(), Some(&origin));
    owner.backup()?;
    owner.migrate()?;
    owner.promote_authority_v1()?;
    let observed = activation::observe_authority_v1(
        &origin.control,
        origin.operation,
        Incarnation::from_bytes([125; 16]),
    )?;
    match observed.basis {
        activation::AuthorityV1Basis::FreshGenesis {
            coordinator_origin_digest,
            ..
        } => assert_eq!(coordinator_origin_digest, Some(origin.digest()?)),
        _ => anyhow::bail!("unexpected managed candidate basis"),
    }
    assert!(!observed.catalog.activated);
    assert!(
        owner.settle_authority_v1().is_err(),
        "disabled native activation must remain closed"
    );
    let lease = owner.into_service_lease();
    let resumed = CatalogGenesis::begin_managed(lease, &origin)?;
    assert_eq!(resumed.receipt()?.stage, GenesisStage::Promoted);
    Ok(())
}

fn open_settled_managed_wal(
    origin: &ManagedGenesisOrigin,
) -> Result<(ServiceLease, ServiceRegistry)> {
    existing_owned_control(origin)?;
    let root = &origin.control;
    let genesis = CatalogGenesis::begin_managed(ServiceLease::acquire(root)?, origin)?;
    let genesis = activation::tests::qualify_genesis(genesis)?;
    assert_eq!(genesis.settle_authority_v1()?.stage, GenesisStage::Settled);

    let lease = genesis.into_service_lease();
    let registry = ServiceRegistry::open_for_service(&lease, origin.namespace)?;
    Ok((lease, registry))
}

fn registry_file_set(root: &Path) -> Result<[Vec<u8>; 3]> {
    Ok([
        fs::read(root.join(DATABASE))?,
        fs::read(root.join(LOG))?,
        fs::read(root.join(SHARED))?,
    ])
}

#[test]
fn settled_managed_genesis_restarts_after_clean_wal_shutdown() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let origin = origin(&temporary.path().canonicalize()?);
    let root = &origin.control;
    let (lease, registry) = open_settled_managed_wal(&origin)?;
    registry.connection.execute(
        "UPDATE index_catalog_meta SET revision=revision+1 WHERE id=1",
        [],
    )?;
    let committed = registry
        .catalog_state()?
        .context("missing committed catalog")?;
    assert_eq!(committed.revision.get(), 3);
    require_managed_settled(root, &origin)?;
    drop(registry);
    drop(lease);

    let before = registry_file_set(root)?;
    assert!(
        !before[1].is_empty(),
        "the committed catalog must have a retained WAL"
    );
    require_managed_settled(root, &origin)?;

    let lease = ServiceLease::acquire(root)?;
    assert_eq!(
        ServiceRegistry::stopped_wal_catalog_state(&lease)?,
        Some(committed.clone())
    );
    assert_eq!(registry_file_set(root)?, before);
    ServiceRegistry::recover_wal_after_stop(&lease)?;
    let registry = ServiceRegistry::open_for_service(&lease, origin.namespace)?;
    assert_eq!(registry.catalog_state()?, Some(committed));
    Ok(())
}

#[test]
fn settled_managed_genesis_refuses_a_damaged_wal_frame_without_writing() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let origin = origin(&temporary.path().canonicalize()?);
    let (lease, registry) = open_settled_managed_wal(&origin)?;
    registry.connection.execute(
        "UPDATE index_catalog_meta SET revision=revision+1 WHERE id=1",
        [],
    )?;
    drop(registry);
    drop(lease);

    let wal = origin.control.join(LOG);
    let mut damaged = fs::read(&wal)?;
    // Flip a byte in the first complete frame's page, past both headers.
    damaged[32 + 24] ^= 1;
    fs::write(&wal, damaged)?;

    let before = registry_file_set(&origin.control)?;
    let error = require_managed_settled(&origin.control, &origin)
        .expect_err("accepted a damaged WAL frame");
    assert!(format!("{error:#}").contains("WAL frame checksum mismatch"));
    assert_eq!(registry_file_set(&origin.control)?, before);
    Ok(())
}

#[test]
fn settled_managed_genesis_refuses_a_foreign_namespace_in_wal_without_writing() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let origin = origin(&temporary.path().canonicalize()?);
    let (lease, registry) = open_settled_managed_wal(&origin)?;
    let foreign = Incarnation::from_bytes([126; 16]);
    registry.connection.execute(
        "UPDATE service_meta SET incarnation=?1 WHERE id=1",
        [foreign.to_string()],
    )?;
    assert_eq!(registry.incarnation()?, foreign);
    drop(registry);
    drop(lease);

    let before = registry_file_set(&origin.control)?;
    let error = require_managed_settled(&origin.control, &origin)
        .expect_err("accepted a foreign registry namespace from the WAL");
    assert!(format!("{error:#}").contains("service registry ownership mismatch"));
    assert_eq!(registry_file_set(&origin.control)?, before);
    Ok(())
}

#[test]
fn copied_or_changed_origin_cannot_resume_saved_managed_admission() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let origin = origin(&temporary.path().canonicalize()?);
    existing_owned_control(&origin)?;
    drop(CatalogGenesis::begin_managed(
        ServiceLease::acquire(&origin.control)?,
        &origin,
    )?);
    let saved = fs::read(origin.control.join(INTENT))?;
    assert!(
        CatalogGenesis::begin(
            ServiceLease::acquire(&origin.control)?,
            origin.installer_identity,
            origin.operation
        )
        .is_err()
    );
    let mut changed = origin.clone();
    changed.policy_sha256 = Sha256Digest::from_bytes([126; 32]);
    assert!(
        CatalogGenesis::begin_managed(ServiceLease::acquire(&origin.control)?, &changed).is_err()
    );
    assert_eq!(fs::read(origin.control.join(INTENT))?, saved);
    assert!(!origin.control.join("index-catalog-upgrade.json").exists());
    Ok(())
}

#[test]
fn wrong_existing_namespace_is_not_adopted_or_replaced() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let origin = origin(&temporary.path().canonicalize()?);
    existing_owned_control(&origin)?;
    let lease = ServiceLease::acquire(&origin.control)?;
    let foreign = Incarnation::from_bytes([127; 16]);
    drop(super::super::super::ServiceRegistry::open(
        &origin.control,
        foreign,
    )?);
    let before = fs::read(origin.control.join(DATABASE))?;
    assert!(CatalogGenesis::begin_managed(lease, &origin).is_err());
    assert_eq!(fs::read(origin.control.join(DATABASE))?, before);
    assert!(!origin.control.join(INTENT).exists());
    assert_eq!(
        super::super::super::retained_namespace(&origin.control)?,
        foreign
    );
    Ok(())
}

#[test]
fn absent_origin_keeps_old_receipt_and_basis_serialization() -> Result<()> {
    let root = tempfile::tempdir()?;
    let id = Incarnation::from_bytes([128; 16]);
    let digest = Sha256Digest::from_bytes([129; 32]);
    let owner = CatalogGenesis::begin(ServiceLease::acquire(root.path())?, digest, id)?;
    let encoded = serde_json::to_value(owner.receipt()?)?;
    assert!(encoded.get("coordinator_origin").is_none());
    let basis = activation::AuthorityV1Basis::FreshGenesis {
        operation: id,
        legacy_data_digest: digest,
        coordinator_origin_digest: None,
    };
    assert_eq!(
        serde_json::to_value(basis)?,
        serde_json::json!({
        "kind":"fresh_genesis", "operation":id, "legacy_data_digest":digest })
    );
    Ok(())
}

#[test]
fn full_native_receipt_budget_is_checked_without_creating_any_state() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let base = temporary.path().canonicalize()?;
    let mut origin = origin(&base);
    preflight_managed_origin(&origin)?;
    let long_path = |label: &str| {
        (0..60).fold(base.join(label), |path, _| {
            path.join("bounded-native-path-segment-abcdefghijklmnopqrstuvwxyz")
        })
    };
    origin.install = long_path("install");
    origin.state = long_path("state");
    origin.source = long_path("provider");
    origin.control = origin.state.join("control");
    origin.validate()?;
    assert!(preflight_managed_origin(&origin).is_err());
    assert!(!base.join("state").exists());
    assert!(!base.join("install").exists());
    assert!(!base.join("provider").exists());
    Ok(())
}

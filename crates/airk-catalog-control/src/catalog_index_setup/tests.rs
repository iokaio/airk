// SPDX-License-Identifier: Apache-2.0
//! Native filesystem helpers only. Actual catalog reservation, receipt and
//! transport qualification remains with the integrated management campaign.
use super::*;
use airk_core::{
    catalog_setup::SetupSource,
    index_catalog::CatalogRevision,
    service::{ProjectRegistration, RequestKey},
};

#[cfg(windows)]
#[test]
fn plain_directory_accepts_a_directory_and_refuses_its_junction_as_redirected() -> Result<()> {
    let temporary = airk_host::test_support::tempdir()?;
    let plain = temporary.path().join("plain");
    let junction = temporary.path().join("junction");
    fs::create_dir(&plain)?;
    plain_directory(&fs::symlink_metadata(&plain)?)?;

    let created = std::process::Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(&junction)
        .arg(&plain)
        .output()?;
    ensure!(
        created.status.success(),
        "test junction creation failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    let check = (|| -> Result<_> {
        assert_eq!(junction.canonicalize()?, plain.canonicalize()?);
        Ok(plain_directory(&fs::symlink_metadata(&junction)?))
    })();
    fs::remove_dir(&junction)?;
    let refusal = check?.expect_err("junction accepted as a plain directory");
    assert_eq!(
        refusal.to_string(),
        "native setup refuses redirected directories"
    );
    Ok(())
}

fn fixture() -> Result<(tempfile::TempDir, PathBuf, IndexSetupRequest)> {
    let temp = airk_host::test_support::tempdir()?;
    let base = temp.path().canonicalize()?;
    for name in ["control", "source", "support"] {
        fs::create_dir(base.join(name))?;
    }
    fs::write(base.join("source/original.txt"), b"original source bytes")?;
    let request = IndexSetupRequest {
        caller: Incarnation::from_bytes([1; 16]),
        key: RequestKey {
            namespace: Incarnation::from_bytes([2; 16]),
            epoch: 0,
            nonce: Incarnation::from_bytes([3; 16]),
        },
        expected_catalog_revision: CatalogRevision::INITIAL,
        name: "Explicit index".into(),
        registration: airk_kernel::service_projects::planned_registration(
            &base.join("source"),
            &base.join("data"),
            "fixture",
        )?,
        sources: vec![
            SetupSource {
                canonical_path: base.join("source").to_str().unwrap().into(),
                aliases: vec![],
                owner: true,
            },
            SetupSource {
                canonical_path: base.join("support").to_str().unwrap().into(),
                aliases: vec!["support".into()],
                owner: false,
            },
        ],
        setup_watch: false,
        exclusions: vec![],
        moves: None,
    };
    Ok((temp, base.join("control"), request))
}

#[test]
fn filesystem_review_is_inert_and_distinguishes_storage_actions() -> Result<()> {
    let (_temp, control, request) = fixture()?;
    let data = Path::new(&request.registration.data_root);
    let first = review_filesystem(control.clone(), &request, false)?;
    assert_eq!(
        first.storage_action(),
        SetupStorageAction::CreateMissingLeaf
    );
    let first_digest = first.review_digest()?;
    assert!(!data.exists());
    assert!(fs::read_dir(&control)?.next().is_none());
    assert_eq!(
        fs::read(Path::new(&request.registration.root).join("original.txt"))?,
        b"original source bytes"
    );
    first.parent.create_leaf(data.file_name().unwrap())?;
    drop(first);
    let empty = review_filesystem(control.clone(), &request, false)?;
    assert_eq!(
        empty.storage_action(),
        SetupStorageAction::ClaimExistingEmptyStorage
    );
    assert_ne!(empty.review_digest()?, first_digest);
    drop(empty);
    let owner = data_scope::bind(data, &control, request.key.namespace)?;
    let owned = review_filesystem(control, &request, false)?;
    assert_eq!(
        owned.storage_action(),
        SetupStorageAction::ReuseOwnedStorage
    );
    owner.check()?;
    assert!(!data.join("collections-1.4").exists());
    Ok(())
}

#[test]
fn review_digest_binds_native_encoding_defaults_without_hashing_source_contents() -> Result<()> {
    let (_temp, control, mut request) = fixture()?;
    let first = review_filesystem(control.clone(), &request, false)?;
    let digest = first.review_digest()?;
    assert_eq!(
        first.metadata_plan,
        airk_store::service::registry::catalog::setup::validate_setup_metadata_plan(
            &control, &request
        )?
    );
    let source = Path::new(&request.registration.root).join("original.txt");
    fs::write(&source, b"new saved source contents")?;
    let same_scope = review_filesystem(control.clone(), &request, false)?;
    assert_eq!(same_scope.review_digest()?, digest);
    request.sources[1].aliases = vec!["support_new".into()];
    let changed = review_filesystem(control.clone(), &request, false)?;
    assert_ne!(changed.metadata_plan, first.metadata_plan);
    assert_ne!(changed.review_digest()?, digest);
    assert!(!Path::new(&request.registration.data_root).exists());
    assert!(fs::read_dir(control)?.next().is_none());
    Ok(())
}

#[test]
fn missing_parent_and_occupied_unowned_storage_are_refused_without_creation() -> Result<()> {
    let (_temp, control, mut request) = fixture()?;
    let base = control.parent().unwrap();
    let nested = base.join("missing-parent/data");
    request.registration = airk_kernel::service_projects::planned_registration(
        Path::new(&request.registration.root),
        &nested,
        "fixture",
    )?;
    assert!(review_filesystem(control.clone(), &request, false).is_err());
    assert!(!base.join("missing-parent").exists());
    let occupied = base.join("occupied");
    fs::create_dir(&occupied)?;
    fs::write(occupied.join("user.txt"), b"preserve")?;
    request.registration = airk_kernel::service_projects::planned_registration(
        Path::new(&request.registration.root),
        &occupied,
        "fixture",
    )?;
    assert!(review_filesystem(control.clone(), &request, false).is_err());
    assert!(review_filesystem(control, &request, true).is_err());
    assert_eq!(fs::read(occupied.join("user.txt"))?, b"preserve");
    assert_eq!(fs::read_dir(&occupied)?.count(), 1);
    Ok(())
}

#[test]
fn aliases_use_actual_native_rules_and_private_roots_never_become_sources() -> Result<()> {
    let (_temp, control, mut request) = fixture()?;
    request.sources[1].aliases = vec!["UpperCase".into()];
    request.validate()?; // Catalog syntax is deliberately not native FS proof.
    assert!(review_filesystem(control.clone(), &request, false).is_err());
    request.sources[1].aliases = vec!["support".into()];
    request.sources[1].canonical_path = control.to_str().unwrap().into();
    assert!(review_filesystem(control.clone(), &request, false).is_err());
    assert!(!Path::new(&request.registration.data_root).exists());
    assert!(fs::read_dir(&control)?.next().is_none());
    Ok(())
}

#[test]
fn native_nested_topology_and_reserved_namespace_are_refused_before_storage_effects() -> Result<()>
{
    let (_temp, control, mut request) = fixture()?;
    let source = Path::new(&request.registration.root);
    let nested = source.join("nested");
    fs::create_dir(&nested)?;
    request.sources[1].canonical_path = nested.to_str().unwrap().into();
    request.validate()?; // Pure metadata syntax does not establish native topology.
    assert!(review_filesystem(control.clone(), &request, false).is_err());
    assert!(!Path::new(&request.registration.data_root).exists());
    request.sources[1].canonical_path = control
        .parent()
        .unwrap()
        .join("support")
        .to_str()
        .unwrap()
        .into();
    let reserved = source.join("@support");
    fs::write(&reserved, b"original namespace occupant")?;
    assert!(review_filesystem(control.clone(), &request, false).is_err());
    assert_eq!(fs::read(&reserved)?, b"original namespace occupant");
    assert!(fs::read_dir(control)?.next().is_none());
    assert!(!Path::new(&request.registration.data_root).exists());
    Ok(())
}

#[test]
fn actual_owned_collection_configuration_is_repeatable_and_creates_no_publication() -> Result<()> {
    let (_temp, control, request) = fixture()?;
    let data = Path::new(&request.registration.data_root);
    let review = review_filesystem(control.clone(), &request, false)?;
    review.parent.create_leaf(data.file_name().unwrap())?;
    let bound = data_scope::bind(data, &control, request.key.namespace)?;
    let collection = Collection::initialize(
        data,
        &request.registration.root,
        &request.registration.collection,
        Incarnation::from_bytes([4; 16]),
    )?;
    let selection = collection.select()?;
    let writer = selection.store.lock()?;
    let first = prepare_configuration(&selection, &writer, &request)?;
    let before = fs::read(selection.store.directory().join("roots.json"))?;
    assert_eq!(prepare_configuration(&selection, &writer, &request)?, first);
    assert_eq!(
        fs::read(selection.store.directory().join("roots.json"))?,
        before
    );
    assert!(selection.store.persistent_revision()?.is_none());
    assert_eq!(
        RootConfig::load(selection.store.directory(), &request.registration.root)?.roots,
        BTreeMap::from([("support".into(), request.sources[1].canonical_path.clone())])
    );
    bound.check()?;
    assert_eq!(
        fs::read(Path::new(&request.registration.root).join("original.txt"))?,
        b"original source bytes"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn redirected_parent_or_leaf_is_refused_before_any_foreign_write() -> Result<()> {
    let (_temp, control, request) = fixture()?;
    let base = control.parent().unwrap();
    let parent = base.join("custom-parent");
    let outside = base.join("outside");
    fs::create_dir(&parent)?;
    fs::create_dir(&outside)?;
    let pin = DirectoryPin::open(&parent)?;
    fs::rename(&parent, base.join("original-parent"))?;
    std::os::unix::fs::symlink(&outside, &parent)?;
    assert!(pin.create_leaf(OsStr::new("data")).is_err());
    assert!(!outside.join("data").exists());
    let data = Path::new(&request.registration.data_root);
    std::os::unix::fs::symlink(&outside, data)?;
    assert!(review_filesystem(control, &request, false).is_err());
    assert!(fs::read_dir(&outside)?.next().is_none());
    Ok(())
}

#[cfg(windows)]
#[test]
fn pinned_parent_cannot_be_renamed_until_preparation_releases_its_handle() -> Result<()> {
    let directory = airk_host::test_support::tempdir()?;
    let base = directory.path().canonicalize()?;
    let parent = base.join("parent");
    fs::create_dir(&parent)?;
    let pin = DirectoryPin::open(&parent)?;
    assert!(fs::rename(&parent, base.join("renamed")).is_err());
    pin.create_leaf(OsStr::new("one-leaf"))?;
    assert!(parent.join("one-leaf").is_dir());
    drop(pin);
    fs::rename(&parent, base.join("renamed"))?;
    Ok(())
}

#[test]
fn explicit_setup_never_accepts_a_forged_registration_binding() -> Result<()> {
    let (_temp, control, mut request) = fixture()?;
    request.registration = ProjectRegistration::new(
        request.registration.root.clone(),
        request.registration.data_root.clone(),
        "other".into(),
    )?;
    request.registration.binding = Sha256Digest::from_bytes([7; 32]);
    assert!(review_filesystem(control, &request, false).is_err());
    assert!(!Path::new(&request.registration.data_root).exists());
    Ok(())
}

fn control_setup_draft(
    registry: &mut ServiceRegistry,
    control: &Path,
    nonce: u8,
) -> Result<airk_core::catalog_setup::IndexSetupDraft> {
    control_setup_draft_without(registry, control, nonce, vec![])
}

/// A draft that leaves these parts of the source out.
fn control_setup_draft_without(
    registry: &mut ServiceRegistry,
    control: &Path,
    nonce: u8,
    exclusions: Vec<airk_core::catalog_setup::SetupExclusionSelection>,
) -> Result<airk_core::catalog_setup::IndexSetupDraft> {
    use airk_core::{
        catalog_setup::IndexSetupSelection,
        service::{ControlMethod, ControlResponse},
    };

    let base = control.parent().unwrap();
    let (namespace, epoch) = registry.request_epoch()?;
    let selection = IndexSetupSelection {
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        },
        expected_catalog_revision: registry.catalog_state()?.context("no catalog")?.revision,
        name: "Explicit index".into(),
        primary_root: base.join("source").to_str().unwrap().into(),
        data_root: base.join("data").to_str().unwrap().into(),
        collection: "fixture".into(),
        additional_roots: vec![],
        setup_watch: false,
        exclusions,
    };
    let Some(ControlResponse::CatalogIndexSetupDraft { draft, .. }) =
        crate::catalog_index_setup_control::execute(
            registry,
            control,
            &ControlMethod::CatalogIndexSetupDraft { selection },
        )?
    else {
        anyhow::bail!("expected a setup draft");
    };
    Ok(draft)
}

fn control_setup_fixture() -> Result<(tempfile::TempDir, PathBuf, ServiceRegistry)> {
    let temp = airk_host::test_support::tempdir()?;
    let base = temp.path().canonicalize()?;
    let control = base.join("control");
    crate::local_ipc::prepare_root(&control)?;
    fs::create_dir(base.join("source"))?;
    let registry =
        airk_host::catalog_test_fixture::authority_one(&control, Incarnation::from_bytes([1; 16]))?;
    Ok((temp, control, registry))
}

fn assert_apply_refusal(
    registry: &mut ServiceRegistry,
    control: &Path,
    draft: airk_core::catalog_setup::IndexSetupDraft,
    code: &'static str,
) -> Result<()> {
    use crate::catalog_index_setup_control::{IndexSetupRefused, execute};
    use airk_core::service::ControlMethod;

    let request = draft.request.clone();
    let before = registry.catalog_state()?.context("no catalog")?.revision;
    let error = match execute(
        registry,
        control,
        &ControlMethod::CatalogIndexSetupApply { draft },
    ) {
        Err(error) => error,
        Ok(response) => anyhow::bail!("expected {code}, got {}", serde_json::to_string(&response)?),
    };
    assert_eq!(
        error.downcast_ref::<IndexSetupRefused>(),
        Some(&IndexSetupRefused(code)),
        "{error:#}"
    );
    assert!(
        registry
            .index_setup_receipt(request.caller, &request.key)?
            .is_none()
    );
    assert_eq!(
        registry.catalog_state()?.context("no catalog")?.revision,
        before
    );
    Ok(())
}

#[test]
fn setup_apply_refusals_at_the_native_boundary() -> Result<()> {
    use crate::catalog_index_setup_control::execute;
    use airk_core::service::{ControlMethod, ControlResponse};

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let fresh = control_setup_draft(&mut registry, &control, 12)?;
    let stale = control_setup_draft(&mut registry, &control, 13)?;
    let occupied = control_setup_draft(&mut registry, &control, 14)?;

    let data = control.parent().unwrap().join("data");
    fs::create_dir(&data)?;
    let occupant = data.join("foreign.txt");
    fs::write(&occupant, b"keep")?;
    assert_apply_refusal(
        &mut registry,
        &control,
        occupied,
        "index_setup_storage_occupied",
    )?;
    assert_eq!(fs::read(&occupant)?, b"keep");
    fs::remove_file(occupant)?;
    fs::remove_dir(data)?;

    let apply = ControlMethod::CatalogIndexSetupApply { draft: fresh };
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt }) =
        execute(&mut registry, &control, &apply)?
    else {
        anyhow::bail!("first setup did not succeed");
    };
    assert!(matches!(
        execute(&mut registry, &control, &apply)?,
        Some(ControlResponse::CatalogIndexSetupApplied { receipt: replay }) if replay == receipt
    ));

    let duplicate = control_setup_draft(&mut registry, &control, 15)?;
    assert_eq!(
        duplicate.storage_action,
        SetupStorageAction::ReuseOwnedStorage
    );
    assert_apply_refusal(
        &mut registry,
        &control,
        duplicate,
        "index_setup_already_registered",
    )?;
    assert_apply_refusal(&mut registry, &control, stale, "catalog_revision_changed")?;
    Ok(())
}

#[test]
fn setup_apply_unrecognized_reservation_failure_keeps_outcome_unknown() -> Result<()> {
    use crate::catalog_index_setup_control::execute;
    use airk_core::service::{ControlMethod, ControlResponse};
    use airk_store::service::registry::catalog::setup::IndexSetupReservationRejected;
    use rusqlite::Connection;

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let draft = control_setup_draft(&mut registry, &control, 23)?;
    let request = draft.request.clone();

    // A pending authority fence blocks the reservation without changing the
    // catalog revision, filesystem review, or receipt for this setup key.
    let fence = Incarnation::from_bytes([79; 16]);
    Connection::open(control.join("service-1.4.sqlite3"))?.execute(
        "INSERT INTO index_operation_receipts VALUES(?1,'catalog_management_fenced','prepared',1,x'7b7d')",
        [fence.to_string()],
    )?;
    let review = review(&control, &request)?;
    assert_eq!(review.review_digest()?, draft.review_digest);
    assert_eq!(review.storage_action(), draft.storage_action);
    drop(review);
    let error = registry
        .reserve_index_setup(&request)
        .expect_err("a pending authority fence must block a fresh reservation");
    assert!(error.is::<IndexSetupReservationRejected>(), "{error:#}");
    assert!(error.to_string().contains("pending native authority fence"));

    let response = execute(
        &mut registry,
        &control,
        &ControlMethod::CatalogIndexSetupApply { draft },
    )?;
    assert!(matches!(
        response,
        Some(ControlResponse::CatalogOutcomeUnknown { code, caller, key, request_digest, observation: None })
            if code == "catalog_index_setup_outcome_unknown" && caller == request.caller
                && key == request.key && request_digest == request.identity()?
    ));
    assert!(
        registry
            .index_setup_receipt(request.caller, &request.key)?
            .is_none()
    );
    assert_eq!(
        registry.catalog_state()?.context("no catalog")?.revision,
        request.expected_catalog_revision
    );
    assert!(!Path::new(&request.registration.data_root).exists());
    Ok(())
}

#[test]
fn setup_apply_commit_failure_keeps_outcome_unknown() -> Result<()> {
    use crate::catalog_index_setup_control::execute;
    use airk_core::service::{ControlMethod, ControlResponse};
    use rusqlite::Connection;

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let draft = control_setup_draft(&mut registry, &control, 21)?;
    let request = draft.request.clone();
    let reader = Connection::open_with_flags(
        control.join("service-1.4.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    // A rollback-journal reader can coexist with review and BEGIN IMMEDIATE.
    // Its shared lock prevents the reservation's COMMIT from getting EXCLUSIVE.
    let journal: String = reader.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    assert_eq!(journal, "delete");
    reader.execute_batch("BEGIN")?;
    let revision: i64 = reader.query_row(
        "SELECT revision FROM index_catalog_meta WHERE id=1",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        u64::try_from(revision)?,
        u64::from(request.expected_catalog_revision)
    );

    let response = execute(
        &mut registry,
        &control,
        &ControlMethod::CatalogIndexSetupApply { draft },
    )?;
    assert!(matches!(
        response,
        Some(ControlResponse::CatalogOutcomeUnknown { code, caller, key, request_digest, observation: None })
            if code == "catalog_index_setup_outcome_unknown" && caller == request.caller
                && key == request.key && request_digest == request.identity()?
    ));
    reader.execute_batch("ROLLBACK")?;
    assert!(
        registry
            .index_setup_receipt(request.caller, &request.key)?
            .is_none()
    );
    assert!(!Path::new(&request.registration.data_root).exists());
    Ok(())
}

#[test]
fn setup_apply_accepted_request_keeps_matching_receipt_when_review_fails() -> Result<()> {
    use crate::catalog_index_setup_control::execute;
    use airk_core::service::{CatalogOutcomeObservation, ControlMethod, ControlResponse};

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let draft = control_setup_draft(&mut registry, &control, 22)?;
    let reserved = registry.reserve_index_setup(&draft.request)?;
    let data = PathBuf::from(&draft.request.registration.data_root);
    fs::create_dir(&data)?;
    fs::write(data.join("foreign.txt"), b"keep")?;

    let response = execute(
        &mut registry,
        &control,
        &ControlMethod::CatalogIndexSetupApply { draft },
    )?;
    assert!(matches!(
        response,
        Some(ControlResponse::CatalogOutcomeUnknown {
            code, observation: Some(CatalogOutcomeObservation::IndexSetup { receipt }), ..
        }) if code == "catalog_index_setup_outcome_unknown" && *receipt == reserved
    ));
    assert_eq!(fs::read(data.join("foreign.txt"))?, b"keep");
    Ok(())
}

#[test]
fn a_folder_starts_with_its_reviewed_exclusions() -> Result<()> {
    use crate::catalog_index_setup_control::{IndexSetupRefused, execute};
    use airk_core::{
        catalog_setup::SetupExclusionSelection,
        index_catalog::PathScope,
        service::{ControlMethod, ControlResponse},
    };

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let source = control.parent().unwrap().join("source");
    fs::create_dir_all(source.join("docs/drafts"))?;
    fs::write(source.join("docs/plan.md"), b"plan")?;
    let exclude = |kind, path: &str| SetupExclusionSelection {
        root: None,
        kind,
        path: path.into(),
    };
    let subtree = |path: &str| exclude(PathScope::Subtree, path);
    let long = "x".repeat(200);
    for (code, exclusions) in [
        ("index_setup_exclusion_kind", vec![subtree("docs/plan.md")]),
        (
            "index_setup_exclusion_kind",
            vec![exclude(PathScope::Exact, "docs/drafts")],
        ),
        ("index_setup_exclusion_invalid", vec![subtree("")]),
        ("index_setup_exclusion_invalid", vec![subtree("../source")]),
        (
            "index_setup_exclusion_invalid",
            vec![subtree("docs//drafts")],
        ),
        (
            "index_setup_exclusion_invalid",
            vec![exclude(PathScope::Exact, "*.pdf")],
        ),
        (
            "index_setup_exclusion_invalid",
            vec![SetupExclusionSelection {
                root: Some("unknown".into()),
                ..subtree("docs")
            }],
        ),
        (
            "index_setup_too_many_exclusions",
            (0..65).map(|n| subtree(&format!("d{n}"))).collect(),
        ),
        (
            "index_setup_too_many_exclusions",
            (0..64).map(|n| subtree(&format!("{n:02}{long}"))).collect(),
        ),
    ] {
        let error = control_setup_draft_without(&mut registry, &control, 30, exclusions)
            .expect_err("an exclusion that the user must correct");
        assert_eq!(
            error.downcast_ref::<IndexSetupRefused>(),
            Some(&IndexSetupRefused(code)),
            "{error:#}"
        );
    }

    let draft = control_setup_draft_without(
        &mut registry,
        &control,
        31,
        vec![
            subtree("target"),
            exclude(PathScope::Exact, "docs/plan.md"),
            subtree("docs/drafts"),
            subtree("target"),
        ],
    )?;
    let root = draft.request.registration.root.clone();
    assert_eq!(
        serde_json::to_value(&draft.request.exclusions)?,
        serde_json::json!([
            {"source": root, "kind": "subtree", "path": "docs/drafts"},
            {"source": root, "kind": "exact", "path": "docs/plan.md"},
            {"source": root, "kind": "subtree", "path": "target"},
        ])
    );

    // What the review showed as a file is a directory when it is approved.
    fs::remove_file(source.join("docs/plan.md"))?;
    fs::create_dir(source.join("docs/plan.md"))?;
    assert!(review(&control, &draft.request).is_err());
    fs::remove_dir(source.join("docs/plan.md"))?;
    fs::write(source.join("docs/plan.md"), b"plan")?;

    let apply = ControlMethod::CatalogIndexSetupApply { draft };
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt }) =
        execute(&mut registry, &control, &apply)?
    else {
        anyhow::bail!("setup with exclusions did not succeed");
    };
    let admission = receipt
        .completion
        .as_ref()
        .and_then(|completion| completion.exclusions.clone())
        .context("the receipt names the policy job")?;
    let status = registry
        .catalog_policy_status(receipt.index_id)?
        .context("the folder has a policy")?;
    assert_eq!(status.job, admission.job);
    assert_eq!(status.policy.identity()?, admission.policy_digest);
    assert_eq!(status.policy.denies.len(), 3);
    // The job names the storage as the worker will observe it.
    let work = registry
        .configuration_work(admission.job)?
        .context("the policy job has its configuration")?;
    let registration = &receipt.request.registration;
    let selected = Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?
    .select()?;
    assert_eq!(
        selected.store.service_incarnation()?,
        Some(work.request.incarnation)
    );
    assert_eq!(
        airk_store::service::collection::settings_digest(&selected.store, &registration.root)?,
        work.request.settings
    );
    assert!(matches!(
        execute(&mut registry, &control, &apply)?,
        Some(ControlResponse::CatalogIndexSetupApplied { receipt: replay }) if replay == receipt
    ));
    assert_eq!(fs::read(source.join("docs/plan.md"))?, b"plan");
    Ok(())
}

#[test]
fn an_index_moves_to_other_storage_after_a_review_and_only_once() -> Result<()> {
    use crate::catalog_index_setup_control::{IndexSetupRefused, execute};
    use airk_core::{
        catalog_management::{CatalogEntity, CatalogItem},
        catalog_setup::IndexMoveSelection,
        service::{ControlMethod, ControlResponse},
    };

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let base = control.parent().context("base")?.to_path_buf();
    let setup = control_setup_draft(&mut registry, &control, 41)?;
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt: first }) = execute(
        &mut registry,
        &control,
        &ControlMethod::CatalogIndexSetupApply { draft: setup },
    )?
    else {
        anyhow::bail!("setup did not succeed");
    };
    let review = |registry: &mut ServiceRegistry, data: &Path, nonce: u8| {
        let (namespace, epoch) = registry.request_epoch()?;
        let method = ControlMethod::CatalogIndexMoveDraft {
            selection: IndexMoveSelection {
                key: RequestKey {
                    namespace,
                    epoch,
                    nonce: Incarnation::from_bytes([nonce; 16]),
                },
                expected_catalog_revision: registry.catalog_state()?.context("catalog")?.revision,
                index_id: first.index_id,
                data_root: data.to_str().context("UTF-8")?.into(),
            },
        };
        match execute(registry, &control, &method)? {
            Some(ControlResponse::CatalogIndexSetupDraft { draft, .. }) => Ok(draft),
            other => anyhow::bail!("expected a draft: {}", serde_json::to_string(&other)?),
        }
    };
    let occupied = base.join("occupied");
    fs::create_dir(&occupied)?;
    fs::write(occupied.join("foreign.txt"), b"keep")?;
    for (data, code) in [
        (base.join("data"), "index_move_same_storage"),
        (occupied.clone(), "index_setup_storage_occupied"),
        (base.join("missing/leaf"), "index_setup_path_missing"),
        (base.join("source/index"), "index_setup_paths_overlap"),
    ] {
        let error = review(&mut registry, &data, 42).expect_err(code);
        assert_eq!(
            error.downcast_ref::<IndexSetupRefused>(),
            Some(&IndexSetupRefused(code)),
            "{error:#}"
        );
    }
    assert_eq!(fs::read(occupied.join("foreign.txt"))?, b"keep");

    let target = base.join("elsewhere");
    let draft = review(&mut registry, &target, 43)?;
    assert_eq!(draft.storage_action, SetupStorageAction::CreateMissingLeaf);
    assert!(!target.exists(), "a review creates nothing");
    assert_eq!(draft.request.name, first.request.name);
    assert_eq!(draft.request.sources, first.request.sources);
    let late = review(&mut registry, &base.join("late"), 44)?;

    let apply = ControlMethod::CatalogIndexSetupApply { draft };
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt }) =
        execute(&mut registry, &control, &apply)?
    else {
        anyhow::bail!("the move did not succeed");
    };
    assert_eq!(
        (receipt.index_id, &receipt.source_ids),
        (first.index_id, &first.source_ids)
    );
    assert!(matches!(
        execute(&mut registry, &control, &apply)?,
        Some(ControlResponse::CatalogIndexSetupApplied { receipt: replay }) if replay == receipt
    ));
    let collection = |data: &Path| {
        data.join("collections-1.4")
            .join("fixture")
            .join("service-owner.json")
    };
    assert!(collection(&target).is_file());
    assert!(collection(&base.join("data")).is_file());
    // A review from before the move no longer describes the index, and the move
    // ended its request keys. It changes nothing.
    let revision = registry.catalog_state()?.context("catalog")?.revision;
    let _ = execute(
        &mut registry,
        &control,
        &ControlMethod::CatalogIndexSetupApply { draft: late },
    );
    assert_eq!(
        registry.catalog_state()?.context("catalog")?.revision,
        revision
    );
    assert!(!base.join("late").exists());
    let entity = CatalogEntity::Index { id: first.index_id };
    let Some(CatalogItem::Index(listed)) = registry.catalog_detail(&entity, None)?.item else {
        anyhow::bail!("the index is gone");
    };
    assert_eq!(listed.backing, receipt.request.registration);
    let error = review(&mut registry, &base.join("data"), 45)
        .expect_err("the old storage still waits for its deletion");
    assert_eq!(
        error.downcast_ref::<IndexSetupRefused>(),
        Some(&IndexSetupRefused("index_move_busy")),
        "{error:#}"
    );
    Ok(())
}

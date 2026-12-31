// SPDX-License-Identifier: Apache-2.0
//! Native filesystem helpers only. Actual catalog reservation, receipt and
//! transport qualification remains with the integrated management campaign.
use super::*;
use airk_core::{
    catalog_setup::SetupSource,
    index_catalog::CatalogRevision,
    service::{ProjectRegistration, RequestKey},
};

mod interrupted;

/// A junction on Windows and a symbolic link elsewhere. Neither needs a
/// privilege.
pub(crate) fn link_directory(link: &Path, target: &Path) -> Result<()> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(windows)]
    {
        let plain = |path: &Path| {
            let text = path.to_str().expect("UTF-8 fixture");
            text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
        };
        let created = std::process::Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(plain(link))
            .arg(plain(target))
            .output()?;
        ensure!(
            created.status.success(),
            "test junction creation failed: {}",
            String::from_utf8_lossy(&created.stderr)
        );
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn plain_directory_accepts_a_directory_and_refuses_its_junction_as_redirected() -> Result<()> {
    let temporary = airk_host::test_support::tempdir()?;
    let plain = temporary.path().join("plain");
    let junction = temporary.path().join("junction");
    fs::create_dir(&plain)?;
    plain_directory(&fs::symlink_metadata(&plain)?)?;

    link_directory(&junction, &plain)?;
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
        generated_files: None,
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
    control_setup_draft_choosing(registry, control, nonce, exclusions, None)
}

fn control_setup_draft_choosing(
    registry: &mut ServiceRegistry,
    control: &Path,
    nonce: u8,
    exclusions: Vec<airk_core::catalog_setup::SetupExclusionSelection>,
    generated_files: Option<airk_core::catalog_setup::SetupGeneratedFilesSelection>,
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
        generated_files,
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

    assert_apply_refusal(&mut registry, &control, stale, "catalog_revision_changed")?;
    Ok(())
}

/// One folder may have several indexes, each with storage of its own. The same
/// storage is refused where the person can still choose, at the review. An
/// approval that no review of today would give is refused as well.
#[test]
fn the_same_folder_gets_a_second_index_only_in_storage_of_its_own() -> Result<()> {
    use crate::catalog_index_setup_control::{IndexSetupRefused, execute};
    use airk_core::{
        catalog_setup::{IndexSetupDraft, IndexSetupSelection},
        service::{ControlMethod, ControlResponse},
    };

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let base = control.parent().unwrap().to_path_buf();
    fs::create_dir(base.join("other"))?;
    let drafted =
        |registry: &mut ServiceRegistry, nonce, name: &str, root, data, collection: &str| {
            let (namespace, epoch) = registry.request_epoch()?;
            let selection = IndexSetupSelection {
                key: RequestKey {
                    namespace,
                    epoch,
                    nonce: Incarnation::from_bytes([nonce; 16]),
                },
                expected_catalog_revision: registry
                    .catalog_state()?
                    .context("no catalog")?
                    .revision,
                name: name.into(),
                primary_root: base.join(root).to_str().unwrap().into(),
                data_root: base.join(data).to_str().unwrap().into(),
                collection: collection.into(),
                additional_roots: vec![],
                setup_watch: false,
                exclusions: vec![],
                generated_files: None,
            };
            match execute(
                registry,
                &control,
                &ControlMethod::CatalogIndexSetupDraft { selection },
            ) {
                Ok(Some(ControlResponse::CatalogIndexSetupDraft { draft, .. })) => Ok(Ok(draft)),
                Err(error) => match error.downcast_ref::<IndexSetupRefused>() {
                    Some(IndexSetupRefused(code)) => Ok(Err(*code)),
                    None => Err(error),
                },
                _ => anyhow::bail!("expected a setup draft"),
            }
        };
    let applied = |registry: &mut ServiceRegistry, draft: IndexSetupDraft| -> Result<_> {
        match execute(
            registry,
            &control,
            &ControlMethod::CatalogIndexSetupApply { draft },
        )? {
            Some(ControlResponse::CatalogIndexSetupApplied { receipt }) => Ok(receipt),
            _ => anyhow::bail!("the setup did not succeed"),
        }
    };

    let first = drafted(&mut registry, 31, "Trip", "source", "data", "trip")?.unwrap();
    let earlier = drafted(&mut registry, 32, "trip!", "source", "data", "trip")?.unwrap();
    let kept = applied(&mut registry, first.clone())?;
    let revision = registry.catalog_state()?.context("no catalog")?.revision;

    // The CLI asks first for one data root as its default storage, Admin
    // has one for each folder. Neither review accepts the pair that is in use.
    assert_eq!(
        drafted(&mut registry, 33, "trip!", "source", "data", "trip")?.unwrap_err(),
        "index_setup_already_registered"
    );
    // Another folder cannot have the collection either.
    assert_eq!(
        drafted(&mut registry, 34, "Other", "other", "data", "trip")?.unwrap_err(),
        "index_setup_storage_occupied"
    );
    // The refused reviews reserved nothing.
    assert_eq!(
        registry.catalog_state()?.context("no catalog")?.revision,
        revision
    );

    // An approval of a review from before the first index was added.
    assert_apply_refusal(
        &mut registry,
        &control,
        earlier.clone(),
        "catalog_revision_changed",
    )?;
    // The same approval for the revision of now.
    let mut request = earlier.request;
    request.expected_catalog_revision = revision;
    let forged = IndexSetupDraft::new(
        request,
        SetupStorageAction::ReuseOwnedStorage,
        earlier.review_digest,
    )?;
    assert_apply_refusal(
        &mut registry,
        &control,
        forged,
        "index_setup_already_registered",
    )?;
    // The reservation repeats the check for a caller that skipped the review.
    let mut request = first.request.clone();
    request.key.nonce = Incarnation::from_bytes([35; 16]);
    request.name = "trip!".into();
    request.expected_catalog_revision = revision;
    let refused = registry.reserve_index_setup(&request).unwrap_err();
    assert_eq!(
        crate::catalog_index_setup_control::setup_refusal(&refused),
        Some("index_setup_already_registered"),
        "{refused:#}"
    );
    // A replay of the first approval still answers with its own receipt.
    assert_eq!(applied(&mut registry, first)?, kept);

    let second = drafted(&mut registry, 36, "trip!", "source", "data", "trip-2")?.unwrap();
    let second = applied(&mut registry, second)?;
    assert_ne!(second.index_id, kept.index_id);
    assert_eq!(second.request.registration.collection, "trip-2");
    let separate = drafted(&mut registry, 37, "Trip 3", "source", "data-3", "trip")?.unwrap();
    assert_ne!(applied(&mut registry, separate)?.index_id, kept.index_id);
    Ok(())
}

/// Feedback issue 35. Management keeps each index in a folder of its own inside
/// the installation's data folder. The data folder itself then holds other
/// files, so it takes no index under any collection. A new folder inside it
/// does, and so does the next one.
#[test]
fn a_data_folder_that_holds_storage_folders_takes_no_index_itself() -> Result<()> {
    use crate::catalog_index_setup_control::{IndexSetupRefused, execute};
    use airk_core::{
        catalog_setup::IndexSetupSelection,
        service::{ControlMethod, ControlResponse},
    };

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let base = control.parent().unwrap().to_path_buf();
    fs::create_dir(base.join("other"))?;
    // Setup creates the data folder empty.
    let indexes = base.join("indexes");
    fs::create_dir(&indexes)?;
    let mut nonce = 60;
    let mut drafted = |registry: &mut ServiceRegistry, name: &str, root: &str, data: &Path| {
        nonce += 1;
        let (namespace, epoch) = registry.request_epoch()?;
        let selection = IndexSetupSelection {
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([nonce; 16]),
            },
            expected_catalog_revision: registry.catalog_state()?.context("no catalog")?.revision,
            name: name.into(),
            primary_root: base.join(root).to_str().unwrap().into(),
            data_root: data.to_str().unwrap().into(),
            collection: name.to_lowercase(),
            additional_roots: vec![],
            setup_watch: false,
            exclusions: vec![],
            generated_files: None,
        };
        match execute(
            registry,
            &control,
            &ControlMethod::CatalogIndexSetupDraft { selection },
        ) {
            Ok(Some(ControlResponse::CatalogIndexSetupDraft { draft, .. })) => Ok(Ok(draft)),
            Err(error) => match error.downcast_ref::<IndexSetupRefused>() {
                Some(IndexSetupRefused(code)) => Ok(Err(*code)),
                None => Err(error),
            },
            _ => anyhow::bail!("expected a setup draft"),
        }
    };
    let applied = |registry: &mut ServiceRegistry, draft| -> Result<()> {
        match execute(
            registry,
            &control,
            &ControlMethod::CatalogIndexSetupApply { draft },
        )? {
            Some(ControlResponse::CatalogIndexSetupApplied { .. }) => Ok(()),
            _ => anyhow::bail!("the setup did not succeed"),
        }
    };

    // The first folder, added the way Management adds it.
    let first = drafted(&mut registry, "First", "source", &indexes.join("first"))?.unwrap();
    assert_eq!(first.storage_action, SetupStorageAction::CreateMissingLeaf);
    applied(&mut registry, first)?;

    // No collection name makes the data folder itself usable.
    for name in ["Second", "Second-2", "Second-8"] {
        assert_eq!(
            drafted(&mut registry, name, "other", &indexes)?.unwrap_err(),
            "index_setup_storage_occupied",
            "{name}"
        );
    }
    // A folder of the collection's name inside it is free.
    let second = drafted(&mut registry, "Second", "other", &indexes.join("second"))?.unwrap();
    assert_eq!(second.storage_action, SetupStorageAction::CreateMissingLeaf);
    applied(&mut registry, second)?;
    let third = drafted(&mut registry, "Third", "source", &indexes.join("third"))?.unwrap();
    assert_eq!(third.storage_action, SetupStorageAction::CreateMissingLeaf);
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
fn a_folder_starts_with_its_reviewed_choice_about_generated_files() -> Result<()> {
    use crate::catalog_index_setup_control::execute;
    use airk_core::{
        catalog_setup::{SetupGeneratedFilesSelection, SetupKeptSelection},
        generated_files::{FolderPlace, GeneratedFilesRefused},
        service::{ControlMethod, ControlResponse},
    };
    let (_temp, control, mut registry) = control_setup_fixture()?;
    let source = control.parent().unwrap().join("source");
    fs::create_dir_all(source.join("Runs/1/logs"))?;
    fs::write(source.join("notes.txt"), b"notes")?;
    link_directory(&source.join("linked"), &source.join("Runs"))?;
    let keep = |root: Option<&str>, place| SetupKeptSelection {
        root: root.map(String::from),
        place,
    };
    let choose = |on, kept| Some(SetupGeneratedFilesSelection { on, kept });
    let folder = |path: &str| keep(None, FolderPlace::folder(path));
    let class = |parent: &str, name: &str| keep(None, FolderPlace::class(parent, name));
    let (invalid, many) = (
        GeneratedFilesRefused::InvalidPlace,
        GeneratedFilesRefused::TooManyPlaces,
    );
    let long = "x".repeat(200);
    for (code, kept) in [
        (invalid, vec![folder("")]),
        (invalid, vec![folder("../source")]),
        (invalid, vec![folder("notes.txt")]),
        (invalid, vec![folder("runs/*")]),
        (invalid, vec![class("Runs", "a/b")]),
        (invalid, vec![class("Runs", "")]),
        (invalid, vec![class("Runs", "lo*s")]),
        (invalid, vec![class("notes.txt", "logs")]),
        (invalid, vec![folder("linked")]),
        (invalid, vec![folder("linked/1/logs")]),
        (invalid, vec![class("linked", "logs")]),
        (invalid, vec![folder("Runs/lo\ngs")]),
        (invalid, vec![class("Runs", "lo\tgs")]),
        (
            invalid,
            vec![keep(Some("unknown"), FolderPlace::folder("logs"))],
        ),
        (many, (0..65).map(|at| folder(&format!("d{at}"))).collect()),
        (
            many,
            (0..60)
                .map(|at| folder(&format!("{at:02}{long}")))
                .collect(),
        ),
        // The whole selection has the budget of a receipt.
        (
            many,
            (0..64)
                .map(|at| folder(&format!("{at:02}{long}/{long}")))
                .collect(),
        ),
    ] {
        let chosen = choose(true, kept);
        let error = control_setup_draft_choosing(&mut registry, &control, 30, vec![], chosen)
            .expect_err("a place that the user must correct");
        let refused = error.downcast_ref::<GeneratedFilesRefused>().copied();
        assert_eq!(refused, Some(code), "{error:#}");
    }

    // Without a choice, and with the one that AIRK makes, the request is the same.
    let plain = control_setup_draft_without(&mut registry, &control, 31, vec![])?;
    let chosen = choose(true, vec![]);
    let same = control_setup_draft_choosing(&mut registry, &control, 31, vec![], chosen)?;
    assert_eq!(same, plain);

    // Windows finds a folder in any spelling, and it is stored in its own.
    let runs = if cfg!(windows) { "RUNS" } else { "Runs" };
    let kept = vec![class(runs, "logs"), folder("docs/old"), folder("docs/old")];
    let chosen = choose(true, kept);
    let draft = control_setup_draft_choosing(&mut registry, &control, 32, vec![], chosen)?;
    let root = draft.request.registration.root.clone();
    assert_eq!(
        serde_json::to_value(&draft.request.generated_files)?,
        serde_json::json!({"rule": 1, "on": true, "kept": [
            {"source": root, "place": {"path": "docs/old"}},
            {"source": root, "place": {"parent": "Runs", "name": "logs"}},
        ]})
    );
    // What the review showed as a missing folder is a file when it is approved.
    fs::create_dir(source.join("docs"))?;
    fs::write(source.join("docs/old"), b"file")?;
    assert!(review(&control, &draft.request).is_err());
    fs::remove_dir_all(source.join("docs"))?;

    let apply = ControlMethod::CatalogIndexSetupApply { draft };
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt }) =
        execute(&mut registry, &control, &apply)?
    else {
        anyhow::bail!("setup with a choice did not succeed");
    };
    let status = registry
        .catalog_policy_status(receipt.index_id)?
        .context("the folder has a policy")?;
    let choices = status.policy.generated_files.context("the choice")?;
    let id = receipt.source_ids[0];
    assert!(choices.on);
    assert_eq!(
        choices.kept,
        [
            FolderPlace::folder("docs/old").in_root(id),
            FolderPlace::class("Runs", "logs").in_root(id),
        ]
    );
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

/// What an index says about generated files: `generated-files.json` in its
/// storage, and the choices of its source policy.
#[derive(Clone, Debug, PartialEq)]
struct GeneratedFilesRule {
    file: Option<Vec<u8>>,
    choices: Option<airk_core::generated_files::GeneratedFilesChoices>,
}

fn generated_files_file(registration: &ProjectRegistration) -> Result<PathBuf> {
    let collection = Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?;
    let directory = collection.select()?.store.directory().to_path_buf();
    Ok(directory.join("generated-files.json"))
}

/// Save an applied policy without exclusions, as after the user's own change.
fn choose_generated_files(
    control: &Path,
    receipt: &airk_core::catalog_setup::IndexSetupReceipt,
    choices: &airk_core::generated_files::GeneratedFilesChoices,
) -> Result<()> {
    save_applied_policy(control, receipt, choices, vec![], false)
}

/// `by_airk`: AIRK made this change for the size, and no complete scan followed.
fn save_applied_policy(
    control: &Path,
    receipt: &airk_core::catalog_setup::IndexSetupReceipt,
    choices: &airk_core::generated_files::GeneratedFilesChoices,
    denies: Vec<airk_core::source_policy::DenyRule>,
    by_airk: bool,
) -> Result<()> {
    use airk_core::{
        catalog_policy::{PolicySnapshot, SourcePolicyApplyReport},
        source_policy::{POLICY_SCHEMA, SourcePolicy, SourceRoot},
    };
    let registration = &receipt.request.registration;
    let policy = SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: receipt.index_id,
        owner_binding: registration.binding,
        namespace: "collections-1.4".into(),
        collection: registration.collection.clone(),
        epoch: CatalogRevision::INITIAL,
        roots: vec![SourceRoot {
            id: receipt.source_ids[0],
            canonical_path: registration.root.clone(),
            owner: true,
            aliases: vec![],
        }],
        positive_includes: None,
        denies,
        generated_files: Some(choices.clone()),
    };
    let digest = policy.identity()?;
    let snapshot = PolicySnapshot {
        schema: 1,
        operation_id: receipt.operation_id,
        policy,
        job: digest,
        application: Some(SourcePolicyApplyReport {
            observed_unix_ms: 1,
            policy_digest: digest,
            operation_id: receipt.operation_id,
            removal_publication: None,
            no_index: true,
            removed_artifacts: 0,
            retired_components: vec![],
            physical_cleanup_pending: false,
            reclaimed_files: 0,
            reclaimed_bytes: None,
            cleanup_error: None,
        }),
        application_job: Some(digest),
        last_error: None,
        size_adjustment_open: by_airk,
        remembered: Vec::new(),
    };
    let registry = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
    let index = receipt.index_id.to_string();
    registry.execute(
        "UPDATE index_catalog_meta SET policy_contract=1 WHERE id=1",
        [],
    )?;
    registry.execute(
        "INSERT INTO index_source_policies(index_id,payload,completion_reserve) VALUES(?1,?2,x'')
         ON CONFLICT(index_id) DO UPDATE SET payload=excluded.payload",
        rusqlite::params![index, serde_json::to_vec(&snapshot)?],
    )?;
    registry.execute(
        "UPDATE index_definitions SET policy_epoch=?1,policy_digest=?2 WHERE id=?3",
        rusqlite::params![
            i64::try_from(CatalogRevision::INITIAL.get())?,
            digest.to_string(),
            index
        ],
    )?;
    Ok(())
}

/// The review and the request of a move say nothing about it. The service takes
/// it from the index, also if the move stops halfway.
#[test]
fn an_index_that_moves_keeps_its_rule_for_generated_files() -> Result<()> {
    use crate::catalog_index_setup_control::execute;
    use airk_core::{
        catalog_setup::IndexMoveSelection,
        generated_files::{GeneratedFilesChoices, KeptClass, KeptFolder, KeptFolders},
        service::{ControlMethod, ControlResponse},
    };

    let on = br#"{"schema":1,"rule":1}"#.to_vec();
    let kept = |source| GeneratedFilesChoices {
        rule: 1,
        on: true,
        kept: vec![
            KeptFolders::Folder(KeptFolder {
                root: source,
                path: "exports/runs".into(),
            }),
            KeptFolders::Class(KeptClass {
                root: source,
                parent: "sessions".into(),
                name: "events".into(),
            }),
        ],
    };
    let off = |_| GeneratedFilesChoices {
        rule: 1,
        on: false,
        kept: vec![],
    };
    type Choose = fn(airk_core::index_catalog::SourceRootId) -> GeneratedFilesChoices;
    let cases: [(&str, bool, Option<Choose>); 5] = [
        ("only suggested", false, None),
        ("on by default", true, None),
        ("on with kept folders", true, Some(kept)),
        ("turned off", true, Some(off)),
        ("turned off in an older index", false, Some(off)),
    ];
    for (case, default, choose) in cases {
        for stops in [false, true] {
            let (_temp, control, mut registry) = control_setup_fixture()?;
            let base = control.parent().context("base")?.to_path_buf();
            let draft = control_setup_draft(&mut registry, &control, 61)?;
            let applied = |response| match response {
                Some(ControlResponse::CatalogIndexSetupApplied { receipt }) => Ok(receipt),
                other => anyhow::bail!("{case}: {}", serde_json::to_string(&other)?),
            };
            let setup = ControlMethod::CatalogIndexSetupApply { draft };
            let first = applied(execute(&mut registry, &control, &setup)?)?;
            // An ordinary new index still gets the rule.
            assert_eq!(first.generated_files, None);
            let before = generated_files_file(&first.request.registration)?;
            assert_eq!(fs::read(&before)?, on);
            if !default {
                fs::remove_file(&before)?;
            }

            let (namespace, epoch) = registry.request_epoch()?;
            let review = ControlMethod::CatalogIndexMoveDraft {
                selection: IndexMoveSelection {
                    key: RequestKey {
                        namespace,
                        epoch,
                        nonce: Incarnation::from_bytes([62; 16]),
                    },
                    expected_catalog_revision: registry
                        .catalog_state()?
                        .context("catalog")?
                        .revision,
                    index_id: first.index_id,
                    data_root: base.join("elsewhere").to_str().context("UTF-8")?.into(),
                },
            };
            let Some(ControlResponse::CatalogIndexSetupDraft { draft, .. }) =
                execute(&mut registry, &control, &review)?
            else {
                anyhow::bail!("{case}: no review");
            };
            assert!(!serde_json::to_string(&draft)?.contains("generated"));
            // The choice is made after the review, so only the service knows it.
            let choices = choose.map(|choose| choose(first.source_ids[0]));
            if let Some(choices) = &choices {
                choose_generated_files(&control, &first, choices)?;
            }
            if stops {
                registry.reserve_index_setup(&draft.request)?;
                drop(registry);
                registry = ServiceRegistry::open(&control, namespace)?;
            }
            let apply = ControlMethod::CatalogIndexSetupApply { draft };
            let moved = applied(execute(&mut registry, &control, &apply)?)?;
            let expected = GeneratedFilesRule {
                file: default.then(|| on.clone()),
                choices,
            };
            assert_eq!(
                moved.generated_files.is_some(),
                expected.file.is_some() || expected.choices.is_some(),
                "{case}"
            );
            let after = generated_files_file(&moved.request.registration)?;
            assert_ne!(after, before);
            let policy = registry.catalog_policy_status(moved.index_id)?;
            assert_eq!(
                GeneratedFilesRule {
                    file: after.exists().then(|| fs::read(&after)).transpose()?,
                    choices: policy
                        .as_ref()
                        .and_then(|policy| policy.policy.generated_files.clone()),
                },
                expected,
                "{case}"
            );
            // The first job of the new storage applies exactly this policy.
            if let Some(policy) = policy {
                let binding = moved.request.registration.binding;
                let mut lease = airk_store::service::ProjectLease::acquire(&control, binding)?;
                registry.admit_worker(&mut lease)?;
                let job = registry
                    .claim_job(&lease)?
                    .context("the policy job waits")?;
                assert_eq!(job.id, policy.job, "{case}");
            }
            let Some(ControlResponse::CatalogIndexSetupApplied { receipt }) =
                execute(&mut registry, &control, &apply)?
            else {
                anyhow::bail!("{case}: the same request gives another answer");
            };
            assert_eq!(receipt, moved);
        }
    }
    Ok(())
}

/// AIRK leaves something out for the size once, until a complete scan. A move is
/// no such scan, also if the service restarts in the middle of it. The change can
/// be the rule for generated files alone, or name a folder too.
#[test]
fn a_moved_index_waits_for_a_complete_scan_before_airk_leaves_out_more() -> Result<()> {
    use crate::{
        catalog_index_setup_control::execute,
        catalog_source_change_control::size_adjustment::{
            MeasurementObsolete, draft_for_oversized,
        },
    };
    use airk_core::{
        catalog_policy::SourcePolicyApplyReport,
        catalog_setup::IndexMoveSelection,
        generated_files::GeneratedFilesChoices,
        index_catalog::{DenyId, PathScope},
        service::{ControlMethod, ControlResponse, JobKind, JobOutcome},
        size_exclusions::{OversizedFolder, SizeExclusion, SizeLimit},
        source_policy::{DenyReason, DenyRule, OversizedIndex},
    };
    let size = SizeExclusion {
        limit: SizeLimit::Files,
        allowed: 100,
        measured: 180,
        source_bytes: 0,
        files: 90,
        extracted_bytes: None,
    };
    for (by_airk, folder, stops) in [
        (true, false, false),
        (true, false, true),
        (true, true, true),
        // The last change was the user's, or a complete scan followed it.
        (false, true, false),
    ] {
        let case = format!("by AIRK {by_airk}, a folder {folder}, a restart {stops}");
        let (_temp, control, mut registry) = control_setup_fixture()?;
        let base = control.parent().context("base")?.to_path_buf();
        for name in ["runs", "exports"] {
            fs::create_dir(base.join("source").join(name))?;
        }
        let applied = |response| match response {
            Some(ControlResponse::CatalogIndexSetupApplied { receipt }) => Ok(receipt),
            other => anyhow::bail!("{case}: {}", serde_json::to_string(&other)?),
        };
        let draft = control_setup_draft(&mut registry, &control, 91)?;
        let setup = ControlMethod::CatalogIndexSetupApply { draft };
        let first = applied(execute(&mut registry, &control, &setup)?)?;
        let denies = folder.then(|| DenyRule {
            source_root_id: first.source_ids[0],
            kind: PathScope::Subtree,
            path: "runs".into(),
            rule_id: DenyId::from_identity(Incarnation::from_bytes([92; 16])),
            reason: DenyReason::Size,
            created_epoch: CatalogRevision::INITIAL,
            size: Some(size),
        });
        let choices = GeneratedFilesChoices::turned_on();
        let denies = denies.into_iter().collect();
        save_applied_policy(&control, &first, &choices, denies, by_airk)?;

        let key = |registry: &mut ServiceRegistry, nonce| -> Result<_> {
            let (namespace, epoch) = registry.request_epoch()?;
            let nonce = Incarnation::from_bytes([nonce; 16]);
            Ok(RequestKey {
                namespace,
                epoch,
                nonce,
            })
        };
        let request = ControlMethod::CatalogIndexMoveDraft {
            selection: IndexMoveSelection {
                key: key(&mut registry, 93)?,
                expected_catalog_revision: registry.catalog_state()?.context("catalog")?.revision,
                index_id: first.index_id,
                data_root: base.join("elsewhere").to_str().context("UTF-8")?.into(),
            },
        };
        let Some(ControlResponse::CatalogIndexSetupDraft { draft, .. }) =
            execute(&mut registry, &control, &request)?
        else {
            anyhow::bail!("{case}: no review");
        };
        if stops {
            registry.reserve_index_setup(&draft.request)?;
            drop(registry);
            registry = ServiceRegistry::open(&control, Incarnation::from_bytes([1; 16]))?;
        }
        let apply = ControlMethod::CatalogIndexSetupApply { draft };
        let moved = applied(execute(&mut registry, &control, &apply)?)?;
        let project = moved.request.registration.binding;
        assert_ne!(project, first.request.registration.binding);
        let status = |registry: &ServiceRegistry| -> Result<_> {
            let status = registry.catalog_policy_status(moved.index_id)?;
            status.context("the policy goes along")
        };
        let policy = status(&registry)?;
        assert_eq!(policy.size_adjustment_open, by_airk, "{case}");

        // The worker of the new storage applies the policy.
        let mut lease = airk_store::service::ProjectLease::acquire(&control, project)?;
        registry.admit_worker(&mut lease)?;
        registry
            .claim_job_id(&lease, policy.job)?
            .context("the policy job waits")?;
        let digest = policy.policy.identity()?;
        let report = SourcePolicyApplyReport {
            observed_unix_ms: 1_500,
            policy_digest: digest,
            operation_id: policy.operation_id,
            no_index: true,
            removal_publication: None,
            removed_artifacts: 0,
            physical_cleanup_pending: false,
            reclaimed_files: 0,
            reclaimed_bytes: None,
            cleanup_error: None,
            retired_components: vec![],
        };
        registry.record_configuration_result(
            &lease,
            policy.job,
            &serde_json::to_value(&report)?,
        )?;
        let done = || JobOutcome::Succeeded { revision: None };
        registry.complete_job(&lease, policy.job, done())?;
        registry.catalog_record_policy_job(moved.index_id, policy.operation_id)?;

        // Every scan ends too large but for one in between.
        let scan = |registry: &mut ServiceRegistry, nonce: u8, outcome| -> Result<_> {
            let job = match registry.claim_job(&lease)? {
                Some(job) => job,
                None => {
                    let nonce = Incarnation::from_bytes([nonce; 16]);
                    let caller = Incarnation::from_bytes([1; 16]);
                    registry.enqueue_internal(project, caller, JobKind::Index, nonce)?;
                    registry.claim_job(&lease)?.context("a scan waits")?
                }
            };
            registry.complete_scan_at(&lease, job.id, outcome, 1_000, false, None, Some(digest))?;
            Ok(job.id)
        };
        let too_large = || JobOutcome::Failed {
            code: "index_capture_source_file_limit_exceeded".into(),
        };
        let leave_out = |registry: &mut ServiceRegistry, job, nonce| -> Result<_> {
            let index = registry
                .catalog_index_for_binding(project)?
                .context("index")?;
            let measured = OversizedIndex {
                job,
                source_revision: index.source_revision,
                policy: Some(digest),
                generated_files: false,
                folders: vec![OversizedFolder {
                    source: moved.request.registration.root.clone(),
                    path: "exports".into(),
                    size,
                }],
            };
            let key = key(registry, nonce)?;
            draft_for_oversized(registry, &control, project, &measured, key, 2_000)
        };
        let job = scan(&mut registry, 94, too_large())?;
        if by_airk {
            let refused = leave_out(&mut registry, job, 95).unwrap_err();
            assert_eq!(
                refused.downcast_ref::<MeasurementObsolete>(),
                Some(&MeasurementObsolete::AlreadyAdjusted),
                "{case}: {refused:#}"
            );
            assert!(status(&registry)?.size_adjustment_open, "{case}");
            scan(&mut registry, 96, done())?;
            assert!(!status(&registry)?.size_adjustment_open, "{case}");
            let job = scan(&mut registry, 97, too_large())?;
            leave_out(&mut registry, job, 98)?;
        } else {
            leave_out(&mut registry, job, 95)?;
        }
    }
    Ok(())
}

/// The longest list of kept places that a new index can have goes along when it
/// moves to a longer storage path. A list that is too long for a move says so.
#[test]
fn an_index_moves_with_every_place_that_it_can_keep() -> Result<()> {
    use crate::catalog_index_setup_control::execute;
    use airk_core::{
        catalog_setup::{
            IndexMoveSelection, IndexSetupDraft, SetupGeneratedFilesSelection, SetupKeptSelection,
            setup_policy, setup_source_ids,
        },
        generated_files::{FolderPlace, GeneratedFilesChoices, GeneratedFilesRefused},
        service::{ControlMethod, ControlResponse},
    };
    let (_temp, control, mut registry) = control_setup_fixture()?;
    let base = control.parent().context("base")?.to_path_buf();
    // Few long paths, so that the receipt of a move has less room for them than
    // the request of a new index.
    let choose = |length: usize| {
        let path = (0..length).map(|at| if at % 50 == 1 { '/' } else { 'n' });
        let path = path.collect::<String>();
        let kept = (0..4).map(|at| SetupKeptSelection {
            root: None,
            place: FolderPlace::folder(format!("{at}{path}n")),
        });
        SetupGeneratedFilesSelection {
            on: true,
            kept: kept.collect(),
        }
    };
    let (mut fits, mut too_long) = (100_usize, 4000);
    let mut largest: Option<IndexSetupDraft> = None;
    while too_long - fits > 1 {
        let length = fits.midpoint(too_long);
        let chosen = Some(choose(length));
        match control_setup_draft_choosing(&mut registry, &control, 81, vec![], chosen) {
            Ok(draft) => (fits, largest) = (length, Some(draft)),
            Err(error) => {
                let refused = error.downcast_ref::<GeneratedFilesRefused>();
                assert_eq!(
                    refused,
                    Some(&GeneratedFilesRefused::TooManyPlaces),
                    "{error:#}"
                );
                too_long = length;
            }
        }
    }
    let largest = largest.context("some list fits")?.request;
    let policy = setup_policy(&largest, &setup_source_ids(&largest)?, None)?;
    let choices = policy.and_then(|policy| policy.generated_files);
    let choices = choices.context("choices")?;

    let draft = control_setup_draft(&mut registry, &control, 81)?;
    let setup = ControlMethod::CatalogIndexSetupApply { draft };
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt: first }) =
        execute(&mut registry, &control, &setup)?
    else {
        anyhow::bail!("setup did not succeed");
    };
    let too_many = (0..64).map(|at| {
        FolderPlace::folder(format!("{at:02}{}", "n".repeat(170))).in_root(first.source_ids[0])
    });
    let too_many = GeneratedFilesChoices::new(true, too_many.collect());
    let (namespace, epoch) = registry.request_epoch()?;
    let review = ControlMethod::CatalogIndexMoveDraft {
        selection: IndexMoveSelection {
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([82; 16]),
            },
            expected_catalog_revision: registry.catalog_state()?.context("catalog")?.revision,
            index_id: first.index_id,
            data_root: base.join("m".repeat(200)).to_str().context("UTF-8")?.into(),
        },
    };
    choose_generated_files(&control, &first, &too_many)?;
    let error = execute(&mut registry, &control, &review)
        .err()
        .context("the receipt of the move cannot name them")?;
    let refused = error.downcast_ref::<GeneratedFilesRefused>();
    assert_eq!(
        refused,
        Some(&GeneratedFilesRefused::TooManyPlaces),
        "{error:#}"
    );

    choose_generated_files(&control, &first, &choices)?;
    let Some(ControlResponse::CatalogIndexSetupDraft { draft, .. }) =
        execute(&mut registry, &control, &review)?
    else {
        anyhow::bail!("no review of the move");
    };
    let apply = ControlMethod::CatalogIndexSetupApply { draft };
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt }) =
        execute(&mut registry, &control, &apply)?
    else {
        anyhow::bail!("the move did not succeed");
    };
    assert_eq!(receipt.generated_files_choices(), Some(&choices));
    let policy = registry.catalog_policy_status(first.index_id)?;
    let policy = policy.context("the policy goes along")?.policy;
    assert_eq!(policy.generated_files, Some(choices));
    Ok(())
}

/// A choice that is made while a move is under way is newer than what the move
/// carries, so the move does not go on. A setting that nobody can read is no
/// missing one.
#[test]
fn a_move_never_drops_a_newer_choice_about_generated_files_or_a_damaged_setting() -> Result<()> {
    use crate::catalog_index_setup_control::execute;
    use airk_core::{
        catalog_setup::SetupMove,
        generated_files::GeneratedFilesChoices,
        service::{ControlMethod, ControlResponse},
    };

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let base = control.parent().context("base")?.to_path_buf();
    let draft = control_setup_draft(&mut registry, &control, 71)?;
    let setup = ControlMethod::CatalogIndexSetupApply { draft };
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt: first }) =
        execute(&mut registry, &control, &setup)?
    else {
        anyhow::bail!("setup did not succeed");
    };
    let file = generated_files_file(&first.request.registration)?;
    fs::write(&file, br#"{"schema":1,"rule":9}"#)?;
    let refused = registry.movable_index(first.index_id).err();
    let refused = format!("{:#}", refused.context("a damaged setting")?);
    assert!(refused.contains("setting for generated files"), "{refused}");
    fs::write(&file, br#"{"schema":1,"rule":1}"#)?;

    let index = registry.movable_index(first.index_id)?;
    let mut request = first.request.clone();
    request.key.nonce = Incarnation::from_bytes([72; 16]);
    request.expected_catalog_revision = registry.catalog_state()?.context("catalog")?.revision;
    request.moves = Some(SetupMove {
        index_id: first.index_id,
        from: first.request.registration.binding,
        definition_revision: index.definition_revision,
        source_revision: index.source_revision,
    });
    let elsewhere = base.join("elsewhere");
    request.registration = ProjectRegistration::new(
        first.request.registration.root.clone(),
        elsewhere.to_str().context("UTF-8")?.into(),
        first.request.registration.collection.clone(),
    )?;
    let reserved = registry.reserve_index_setup(&request)?;
    let choices = GeneratedFilesChoices {
        on: false,
        ..GeneratedFilesChoices::turned_on()
    };
    choose_generated_files(&control, &first, &choices)?;
    let refused = super::prepare(&registry, &control, super::review(&control, &request)?)
        .err()
        .context("the move carries an older choice")?;
    assert!(
        format!("{refused:#}").contains("review is stale"),
        "{refused:#}"
    );
    assert!(!elsewhere.exists());
    assert_eq!(reserved.generated_files.context("default")?.choices, None);
    let policy = registry.catalog_source_policy(first.index_id)?;
    assert_eq!(policy.context("policy")?.generated_files, Some(choices));
    Ok(())
}

#[test]
fn only_a_current_review_of_the_caller_is_measured_and_nothing_is_reserved() -> Result<()> {
    use airk_core::service::{ControlMethod, ControlResponse};

    let (_temp, control, mut registry) = control_setup_fixture()?;
    let draft = control_setup_draft(&mut registry, &control, 51)?;
    let mut measure = |draft: &airk_core::catalog_setup::IndexSetupDraft| {
        crate::catalog_index_setup_control::execute(
            &mut registry,
            &control,
            &ControlMethod::CatalogIndexSetupMeasure {
                draft: draft.clone(),
            },
        )
    };
    let Some(ControlResponse::CatalogIndexSetupMeasured { request_digest, .. }) = measure(&draft)?
    else {
        anyhow::bail!("expected an accepted measurement");
    };
    assert_eq!(request_digest, draft.request.identity()?);

    let mut foreign = draft.clone();
    foreign.request.caller = Incarnation::from_bytes([9; 16]);
    let refused = measure(&foreign).err().context("a foreign caller")?;
    assert_eq!(refused.to_string(), "foreign setup caller");
    let mut moves = draft.clone();
    moves.request.moves = Some(airk_core::catalog_setup::SetupMove {
        index_id: airk_core::index_catalog::IndexId::from_identity(Incarnation::from_bytes(
            [9; 16],
        )),
        from: ProjectRegistration::new("other".into(), "storage".into(), "other".into())?.binding,
        definition_revision: draft.request.expected_catalog_revision,
        source_revision: draft.request.expected_catalog_revision,
    });
    let refused = measure(&moves).err().context("an index that moves")?;
    assert_eq!(refused.to_string(), "an index that moves keeps its folders");
    let mut changed = draft.clone();
    changed.review_digest = Sha256Digest::from_bytes([9; 32]);
    assert!(measure(&changed).is_err());
    // Another folder under the digest of this review.
    let mut other = draft.clone();
    let elsewhere = control.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere)?;
    let elsewhere = elsewhere.canonicalize()?.to_str().unwrap().to_owned();
    other.request.sources[0].canonical_path = elsewhere.clone();
    other.request.registration = ProjectRegistration::new(
        elsewhere,
        other.request.registration.data_root,
        other.request.registration.collection,
    )?;
    assert!(measure(&other).is_err());

    let request = &draft.request;
    assert!(
        registry
            .index_setup_receipt(request.caller, &request.key)?
            .is_none()
    );
    assert!(!Path::new(&request.registration.data_root).exists());
    Ok(())
}

/// A folder that is added with exclusions is held to its review in the same way.
#[test]
fn a_new_folder_keeps_to_the_excluded_folders_of_its_review() -> Result<()> {
    use crate::reviewed_folders::{ExcludedFolderChanged, ReviewExpired, ReviewedFolders};
    use airk_core::{catalog_setup::SetupExclusion, index_catalog::PathScope};
    let (_temp, _control, plain) = fixture()?;
    let source = PathBuf::from(&plain.sources[0].canonical_path);
    let excluding = |path: &str, nonce: u8| {
        let mut request = plain.clone();
        request.key.nonce = Incarnation::from_bytes([nonce; 16]);
        request.exclusions = vec![SetupExclusion {
            source: plain.sources[0].canonical_path.clone(),
            kind: PathScope::Subtree,
            path: path.into(),
            size: None,
        }];
        request
    };
    let reviews = ReviewedFolders::default();
    // Without exclusions there is nothing to review.
    assert!(reviews.confirm_setup(&plain)?.is_empty());

    fs::create_dir(source.join("secret"))?;
    let request = excluding("secret", 10);
    assert!(
        reviews
            .confirm_setup(&request)
            .unwrap_err()
            .is::<ReviewExpired>()
    );
    reviews.review_setup(&request)?;
    assert_eq!(reviews.confirm_setup(&request)?.len(), 1);

    // Another folder took the path. Neither the first approval nor a second
    // review under the same request accepts it.
    fs::rename(source.join("secret"), source.join("renamed"))?;
    let changed = |result: Result<()>| result.unwrap_err().is::<ExcludedFolderChanged>();
    assert!(changed(reviews.confirm_setup(&request).map(drop)));
    fs::create_dir(source.join("secret"))?;
    assert!(changed(reviews.review_setup(&request).map(drop)));
    assert!(changed(reviews.confirm_setup(&request).map(drop)));

    // A path that the review saw empty stays apart from a missing review.
    let empty = excluding("later", 11);
    reviews.review_setup(&empty)?;
    assert_eq!(reviews.confirm_setup(&empty)?.len(), 1);
    fs::create_dir(source.join("later"))?;
    assert!(changed(reviews.confirm_setup(&empty).map(drop)));

    let fresh = excluding("secret", 12);
    reviews.review_setup(&fresh)?;
    reviews.confirm_setup(&fresh)?;
    reviews.forget_all();
    assert!(
        reviews
            .confirm_setup(&fresh)
            .unwrap_err()
            .is::<ReviewExpired>()
    );
    Ok(())
}

/// The review names the folders that AIRK cannot follow, each in its own source
/// and in the order of the request, from the look that it keeps. A file, a path
/// without a folder and a folder that AIRK can follow are not among them.
#[test]
fn the_review_of_a_new_folder_names_what_airk_cannot_follow() -> Result<()> {
    use crate::reviewed_folders::ReviewedFolders;
    use airk_core::{
        catalog_setup::{SetupExclusion, UntrackedSetupFolder, canonical_setup_exclusions},
        index_catalog::PathScope::{Exact, Subtree},
    };
    let (_temp, _control, plain) = fixture()?;
    let [source, support] = [0, 1].map(|at: usize| plain.sources[at].canonical_path.clone());
    for (root, folder) in [
        (&source, "secret"),
        (&source, "tracked"),
        (&support, "secret"),
        (&support, "notes"),
    ] {
        fs::create_dir(Path::new(root).join(folder))?;
    }
    let excluding =
        |nonce: u8, exclusions: &[(&String, airk_core::index_catalog::PathScope, &str)]| {
            let mut request = plain.clone();
            request.key.nonce = Incarnation::from_bytes([nonce; 16]);
            let exclusions = exclusions.iter().map(|(root, kind, path)| SetupExclusion {
                source: (*root).clone(),
                kind: *kind,
                path: (*path).into(),
                size: None,
            });
            request.exclusions = canonical_setup_exclusions(exclusions.collect());
            request
        };
    let folder = |root: &String, path: &str| UntrackedSetupFolder {
        source: root.clone(),
        path: path.into(),
    };
    let all = [
        (&support, Subtree, "secret"),
        (&support, Subtree, "notes"),
        (&source, Subtree, "tracked"),
        (&source, Subtree, "later"),
        (&source, Exact, "original.txt"),
        (&source, Subtree, "secret"),
    ];

    let reviews = ReviewedFolders::default();
    assert_eq!(reviews.review_setup(&excluding(20, &all))?, []);
    reviews.put_elsewhere(&source, "secret");
    reviews.put_elsewhere(&source, "later");
    reviews.put_elsewhere(&source, "original.txt");
    reviews.put_elsewhere(&support, "notes");
    let request = excluding(21, &all);
    let named = [folder(&source, "secret"), folder(&support, "notes")];
    assert_eq!(reviews.review_setup(&request)?, named);
    assert_eq!(reviews.review_setup(&request)?, named);
    assert_eq!(reviews.confirm_setup(&request)?.len(), 5);
    // One folder is listed too: the reply of a setup has no other place for it.
    let one = excluding(22, &all[5..]);
    assert_eq!(reviews.review_setup(&one)?, named[..1]);
    let other = excluding(23, &all[..1]);
    assert_eq!(reviews.review_setup(&other)?, []);
    assert_eq!(reviews.review_setup(&plain)?, []);
    Ok(())
}

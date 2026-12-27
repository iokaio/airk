// SPDX-License-Identifier: Apache-2.0
use super::*;
#[cfg(windows)]
use crate::service::ProjectLease;

#[test]
fn an_owned_collection_with_slots_and_no_manifest_does_not_create_a_new_index() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("data");
    let root = temp.path().join("source");
    fs::create_dir_all(&data)?;
    fs::create_dir_all(&root)?;
    let root = root.canonicalize()?;
    let root = root.to_str().unwrap();
    let original = Incarnation::from_bytes([41; 16]);
    let collection = Collection::initialize(&data, root, "fixture", original)?;
    assert_eq!(collection.manifest()?.active, original);
    let active = collection.directory.join("active.json");
    fs::remove_file(&active)?;
    let next = Incarnation::from_bytes([42; 16]);
    let opened = Collection::initialize(&data, root, "fixture", next)?;
    assert!(
        !active.try_exists()?,
        "initialization invented a new active selection"
    );
    assert!(
        !opened.slot(next).try_exists()?,
        "initialization invented a new slot"
    );
    let error = opened.manifest().err().context("lost selection opened")?;
    assert!(crate::index::is_corrupt_index_error(&error), "{error:#}");
    assert!(opened.slot(original).is_dir());
    Ok(())
}

#[test]
fn parallel_manifest_readers_exclude_replacement_until_every_reader_releases() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut readers = Vec::new();
    for _ in 0..64 {
        readers.push(super::super::acquire_shared_file(
            root.path(),
            "manifest.lock",
        )?);
    }
    assert!(acquire_file(root.path(), "manifest.lock").is_err());
    while readers.len() > 1 {
        drop(readers.pop());
    }
    assert!(acquire_file(root.path(), "manifest.lock").is_err());
    drop(readers);
    drop(acquire_file(root.path(), "manifest.lock")?);
    let writer = acquire_file(root.path(), "manifest.lock")?;
    assert!(super::super::acquire_shared_file(root.path(), "manifest.lock").is_err());
    drop(writer);
    Ok(())
}
use crate::current::{
    CurrentScope, plain_tests,
    plain_writer::{PlainChange, PlainCommit, PlainPublication, PlainResource, PlainUpsert},
};
use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(windows)]
#[path = "service_private_authority_tests.rs"]
mod private_authority_tests;

#[test]
fn retirement_inventory_is_bounded_by_deletion_batch_not_total_old_files() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let objects = owner.path().join("objects/sources");
    fs::create_dir_all(&objects)?;
    for n in 0..4100u64 {
        fs::write(objects.join(format!("{n:064x}")), b"old")?;
    }
    let (files, _) = retirement_inventory(owner.path())?;
    assert_eq!(files.len(), 4097);
    assert_eq!(fs::read_dir(&objects)?.count(), 4100);
    for path in files.into_iter().take(4096) {
        fs::remove_file(path)?;
    }
    let (files, directories) = retirement_inventory(owner.path())?;
    assert_eq!(files.len(), 4);
    assert_eq!(directories.len(), 3);
    Ok(())
}

#[test]
fn selection_waits_for_short_metadata_handoffs_and_marks_only_real_lock_contention() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let mut lease = Some(acquire_file(owner.path(), "manifest.lock")?);
    let mut attempts = 0;
    // Release only after observing real native contention. Thread startup and
    // timer coalescing must not determine whether a short handoff fits 100 ms.
    let selected = retry_manifest_lock(|| {
        attempts += 1;
        let acquired = acquire_file(owner.path(), "manifest.lock");
        if attempts == 1 {
            assert!(matches!(
                acquired
                    .as_ref()
                    .err()
                    .and_then(|error| error.downcast_ref::<std::fs::TryLockError>()),
                Some(std::fs::TryLockError::WouldBlock)
            ));
            drop(lease.take());
        }
        acquired
    })?;
    assert_eq!(attempts, 2);
    let began = Instant::now();
    let error = manifest_lock(owner.path())
        .err()
        .context("live metadata owner was ignored")?;
    assert!(error.downcast_ref::<SelectionContention>().is_some());
    assert!(
        began.elapsed() >= Duration::from_millis(100) && began.elapsed() < Duration::from_secs(2)
    );
    drop(selected);
    // Native ownership also releases across threads, independently of how
    // quickly the operating system schedules that thread.
    let lease = acquire_file(owner.path(), "manifest.lock")?;
    std::thread::spawn(move || drop(lease)).join().unwrap();
    drop(manifest_lock(owner.path())?);
    fs::write(
        owner.path().join("manifest.lock"),
        b"unknown original bytes",
    )?;
    let error = manifest_lock(owner.path())
        .err()
        .context("invalid lock was accepted")?;
    assert!(error.downcast_ref::<SelectionContention>().is_none());
    assert_eq!(
        fs::read(owner.path().join("manifest.lock"))?,
        b"unknown original bytes"
    );
    Ok(())
}

pub(super) fn initialize(store: &FileStore, root: &str, slot: Incarnation) -> Result<CurrentToken> {
    plain_tests::initialize(
        store,
        &CurrentScope {
            root: root.into(),
            collection: store.collection_id()?.into(),
            incarnation: slot,
        },
    )
}

/// Construct retained predecessor bytes for native receipt custody checks.
#[cfg(any(windows, target_os = "linux"))]
fn initialize_legacy(store: &FileStore, root: &str, slot: Incarnation) -> Result<CurrentToken> {
    use crate::current::{CurrentHead, lexical::LexicalManifest};
    use airk_core::graph_storage::{GraphHead, GraphScope};

    let scope = CurrentScope {
        root: root.into(),
        collection: store.collection_id()?.into(),
        incarnation: slot,
    };
    let lexical = LexicalManifest::empty()?;
    let head = CurrentHead {
        scope: scope.clone(),
        version: 2,
        sequence: 0,
        artifact_root: crate::current::map::empty_root(&scope)?,
        lexical_sequence: 0,
        lexical_commit: lexical.digest()?,
        graph_head: GraphHead::empty(GraphScope {
            root: scope.root.clone(),
            collection: scope.collection.clone(),
            incarnation: slot,
            graph_instance: slot,
            specification: Sha256Digest::from_bytes([5; 32]),
            record_bytes: 16,
        })?,
    };
    let quota = Quota::open_service(store.managed_path()?.root)?;
    let writer = store.lock()?;
    let mut current = store.current_write(&writer, &quota, &scope, 8 << 20)?;
    current.initialize(head.clone())?;
    current.install_initial_lexical_manifest(&head.token()?, &lexical.canonical_bytes()?)?;
    head.token()
}

pub(super) struct ChildGuard(pub(super) Child);
#[test]
fn full_removal_preserves_sources_refuses_unknown_files_and_aliases_and_resumes_after_restart()
-> Result<()> {
    use crate::service::{ProjectLease, registry::ServiceRegistry};
    use airk_core::{
        service::{JobOutcome, ProjectRegistration, RequestKey},
        service_configuration::{ConfigurationRequest, ProjectConfiguration},
    };
    let temporary = tempfile::tempdir()?;
    let source = temporary.path().join("source");
    let data = temporary.path().join("data");
    let control = temporary.path().join("control");
    for path in [&source, &data, &control] {
        fs::create_dir(path)?;
    }
    fs::write(source.join("original.rs"), b"original source")?;
    let source = source.canonicalize()?;
    let data = data.canonicalize()?;
    let root = source.to_str().unwrap();
    let namespace = Incarnation::from_bytes([1; 16]);
    let slot = Incarnation::from_bytes([2; 16]);
    let engine = Sha256Digest::from_bytes([3; 32]);
    let project =
        ProjectRegistration::new(root.into(), data.to_str().unwrap().into(), "fixture".into())?;
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    registry.register(&project)?;
    crate::service::data_scope::bind(&data, &control, namespace)?;
    let collection = Collection::initialize(&data, root, "fixture", slot)?;
    let selected = collection.selected_store()?;
    initialize(&selected, root, slot)?;
    let policy = serde_json::to_vec(&serde_json::json!({"owner_root":root,"enabled":false}))?;
    fs::write(selected.directory().join("vector-policy.json"), &policy)?;
    let mut lease = ProjectLease::acquire(&control, project.binding)?;
    registry.admit_worker(&mut lease)?;
    assert!(collection.derived_cleanup_preview(&lease).is_err());
    let (ns, epoch) = registry.request_epoch()?;
    let request = ConfigurationRequest {
        prepare: false,
        incarnation: slot,
        settings: engine,
        configuration: ProjectConfiguration::Unregister,
    };
    let key = RequestKey {
        namespace: ns,
        epoch,
        nonce: Incarnation::from_bytes([3; 16]),
    };
    let job = registry.enqueue_configuration(project.binding, namespace, &key, &request, engine)?;
    registry.claim_job_id(&lease, job.id)?.unwrap();
    registry.record_configuration_result(
        &lease,
        job.id,
        &serde_json::json!({"unregistration_requested":true}),
    )?;
    registry.complete_job(&lease, job.id, JobOutcome::Succeeded { revision: None })?;
    drop(lease);
    assert!(
        registry.register(&project).is_err(),
        "pending removal fences re-registration"
    );
    let unknown = selected.directory().join("unknown-original.txt");
    fs::write(&unknown, b"keep unknown data")?;
    assert!(
        registry
            .purge_removed_project_turn(project.binding)
            .is_err()
    );
    assert_eq!(fs::read(&unknown)?, b"keep unknown data");
    fs::remove_file(&unknown)?;
    let alias = selected.directory().join("coverage.json");
    fs::hard_link(source.join("original.rs"), &alias)?;
    assert!(
        registry
            .purge_removed_project_turn(project.binding)
            .is_err()
    );
    assert_eq!(fs::read(source.join("original.rs"))?, b"original source");
    fs::remove_file(&alias)?;
    // Exceed one deletion turn to exercise interrupted batches on real files.
    let objects = selected.directory().join("objects/sources");
    fs::create_dir_all(&objects)?;
    for id in 0..4097 {
        fs::write(objects.join(format!("{id:064x}")), b"derived fixture")?;
    }
    // A real request gate still defers physical deletion after the worker drains.
    let request = collection.select()?;
    assert!(
        registry
            .purge_removed_project_turn(project.binding)
            .is_err()
    );
    assert!(selected.plain_index_present()?);
    drop(request);
    drop(selected);
    assert!(
        !registry.purge_removed_project_turn(project.binding)?,
        "one slot is removed per turn"
    );
    drop(registry);
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    let mut complete = false;
    for _ in 0..8 {
        complete = registry.purge_removed_project_turn(project.binding)?;
        if complete {
            break;
        }
        assert!(
            registry.retained_project(project.binding).is_ok(),
            "pending deletion must retain its ownership fence"
        );
    }
    assert!(complete, "bounded removal did not finish after restart");
    assert!(!data.join("collections-1.4/fixture").exists());
    assert!(registry.retained_project(project.binding).is_err());
    assert!(registry.project_was_removed(project.binding)?);
    assert!(registry.source_was_removed(&project.root)?);
    assert!(
        registry.job(job.id).is_err(),
        "detailed job receipts are removed"
    );
    assert!(
        registry
            .register_missing_with_setup(&project, Some(true))
            .is_err(),
        "explicit removal stays opted out"
    );
    assert_eq!(fs::read(source.join("original.rs"))?, b"original source");
    let alternate = ProjectRegistration::new(
        project.root.clone(),
        project.data_root.clone(),
        "alternate".into(),
    )?;
    assert!(
        registry
            .register_missing_with_setup(&alternate, Some(true))
            .is_err(),
        "a default collection must not bypass a removed source's opt-out"
    );
    registry.register(&project)?;
    assert!(!registry.project_was_removed(project.binding)?);
    assert!(!registry.source_was_removed(&project.root)?);
    Ok(())
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn collection_handoff_child() -> Result<()> {
    let Some(data) = std::env::var_os("AIRK_HANDOFF_DATA") else {
        return Ok(());
    };
    let root = std::env::var("AIRK_HANDOFF_ROOT")?;
    let ready =
        PathBuf::from(std::env::var_os("AIRK_HANDOFF_READY").context("missing readiness path")?);
    let mode = std::env::var("AIRK_HANDOFF_MODE")?;
    let collection = Collection::existing(Path::new(&data), &root, "fixture")?;
    let selected = collection.select()?;
    let scope = selected
        .store
        .current_scope(&root, "fixture")?
        .context("initial scope missing")?;
    let expected = selected.store.current_read(&scope)?.token()?;
    let settings = settings_digest(&selected.store, &root)?;
    drop(selected);
    let target = Incarnation::from_bytes([2; 16]);
    let mut replacement =
        collection.begin_replacement(target, Sha256Digest::from_bytes([3; 32]))?;
    initialize(&replacement.store(), &root, target)?;
    replacement.commit_observed(Some(expected), settings, None, &mut |stage| {
        if matches!(
            (mode.as_str(), stage),
            ("before", HandoffStage::BeforeSwitch) | ("after", HandoffStage::AfterSwitch)
        ) {
            fs::write(&ready, b"ready")?;
            loop {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        Ok(())
    })?;
    Ok(())
}

#[test]
fn manifest_process_death_selects_complete_old_or_new_and_pins_retirement() -> Result<()> {
    for mode in ["before", "after"] {
        let fixture = tempfile::tempdir()?;
        let data = fixture.path().join("data");
        let source = fixture.path().join("source");
        fs::create_dir(&data)?;
        fs::create_dir(&source)?;
        fs::write(
            source.join("original.txt"),
            b"Untouched original handoff fixture.",
        )?;
        let source = source.canonicalize()?;
        let root = source.to_str().context("non-UTF-8 fixture")?;
        let collection =
            Collection::initialize(&data, root, "fixture", Incarnation::from_bytes([1; 16]))?;
        let old = collection.select()?;
        let old_token = initialize(&old.store, root, Incarnation::from_bytes([1; 16]))?;
        let ready = fixture.path().join("ready");
        let mut child = ChildGuard(
            Command::new(std::env::current_exe()?)
                .arg("--exact")
                .arg("service::collection::tests::collection_handoff_child")
                .arg("--nocapture")
                .env("AIRK_HANDOFF_DATA", &data)
                .env("AIRK_HANDOFF_ROOT", root)
                .env("AIRK_HANDOFF_READY", &ready)
                .env("AIRK_HANDOFF_MODE", mode)
                .stdout(Stdio::null())
                .stderr(Stdio::inherit())
                .spawn()?,
        );
        let until = Instant::now() + Duration::from_secs(20);
        while !ready.exists() {
            ensure!(
                child.0.try_wait()?.is_none() && Instant::now() < until,
                "handoff child did not reach boundary"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(child);
        collection.recover_abandoned_replacement()?;
        let current = collection.select()?;
        let scope = current
            .store
            .current_scope(root, "fixture")?
            .context("selected scope missing")?;
        let token = current.store.current_read(&scope)?.token()?;
        if mode == "before" {
            assert_eq!(token, old_token);
        } else {
            assert_ne!(token.incarnation, old_token.incarnation);
            assert!(collection.completed_rebuild(Sha256Digest::from_bytes([3; 32]))?);
            assert_eq!(collection.retire()?.removed_directories, 0);
        }
        let old_scope = old
            .store
            .current_scope(root, "fixture")?
            .context("old leased scope missing")?;
        assert_eq!(old.store.current_read(&old_scope)?.token()?, old_token);
        drop(old);
        drop(current);
        assert_eq!(collection.retire()?.removed_directories, 1);
        assert_eq!(
            fs::read(source.join("original.txt"))?,
            b"Untouched original handoff fixture."
        );
    }
    Ok(())
}

#[test]
fn foreign_selection_and_unknown_retirement_files_fail_without_deletion() -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let data = fixture.path().join("data");
    fs::create_dir(&data)?;
    let collection = Collection::initialize(
        &data,
        "/original-root",
        "fixture",
        Incarnation::from_bytes([1; 16]),
    )?;
    let old = collection.selected_store()?;
    let initial = initialize(&old, "/original-root", Incarnation::from_bytes([1; 16]))?;
    assert!(Collection::existing(&data, "/other-root", "fixture").is_err());
    let mut replacement = collection.begin_replacement(
        Incarnation::from_bytes([2; 16]),
        Sha256Digest::from_bytes([4; 32]),
    )?;
    initialize(
        &replacement.store(),
        "/original-root",
        Incarnation::from_bytes([2; 16]),
    )?;
    replacement.commit(Some(initial), settings_digest(&old, "/original-root")?)?;
    drop(replacement);
    let unknown = old.directory().join("keep-my-note.txt");
    fs::write(&unknown, b"Preserve this unrelated note.")?;
    assert_eq!(collection.retire()?.pending, 1);
    assert_eq!(fs::read(unknown)?, b"Preserve this unrelated note.");
    assert!(old.plain_index_present()?);
    Ok(())
}

#[test]
fn integrity_anchor_is_unknown_and_damage_survives_worker_restart() -> Result<()> {
    use super::integrity::{PhysicalAudit, PrivacyEligibility, PublicationBasis};
    use crate::service::{ProjectLease, data_scope, registry::ServiceRegistry};
    use airk_core::service::ProjectRegistration;
    let temporary = tempfile::tempdir()?;
    let base = temporary.path().canonicalize()?;
    let (data, source, control) = (base.join("data"), base.join("source"), base.join("control"));
    for path in [&data, &source, &control] {
        fs::create_dir(path)?;
    }
    let namespace = Incarnation::from_bytes([21; 16]);
    let slot = Incarnation::from_bytes([22; 16]);
    let registration = ProjectRegistration::new(
        source.to_str().unwrap().into(),
        data.to_str().unwrap().into(),
        "fixture".into(),
    )?;
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    registry.register(&registration)?;
    let bound = data_scope::bind(&data, &control, namespace)?;
    let collection = Collection::initialize(&data, &registration.root, "fixture", slot)?;
    let store = collection.selected_store()?;
    let token = initialize(&store, &registration.root, slot)?;
    let scope = store
        .current_owned_scope()?
        .context("fixture scope missing")?;
    let read = store.current_read(&scope)?;
    let mut lease = ProjectLease::acquire(&control, registration.binding)?;
    // Exclusion without registry admission is insufficient.
    assert!(
        collection
            .integrity_owner(&registry, &lease, &bound)
            .is_err()
    );
    registry.admit_worker(&mut lease)?;
    {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let anchor = owner.anchor(&read)?;
        assert_eq!(anchor.head.token()?, token);
        assert_eq!(anchor.basis, PublicationBasis::RetainedHeadMetadataAnchor);
        assert_eq!(anchor.physical_audit, PhysicalAudit::Unknown);
        assert_eq!(
            anchor.privacy,
            PrivacyEligibility::PlatformEvidenceUnavailable
        );
        let damaged = owner.record_damage(&read, token.digest, 123)?;
        assert_eq!(damaged.known_damage.len(), 1);
        assert_eq!(owner.anchor(&read)?.known_damage, damaged.known_damage);
    }
    drop(lease);
    let mut replacement = ProjectLease::acquire(&control, registration.binding)?;
    registry.admit_worker(&mut replacement)?;
    let reopened = Collection::existing(&data, &registration.root, "fixture")?;
    let owner = reopened.integrity_owner(&registry, &replacement, &bound)?;
    let state = owner.anchor(&read)?;
    assert_eq!(state.known_damage.len(), 1);
    assert_eq!(state.known_damage[0].component, token.digest);
    assert_eq!(
        read.token()?,
        token,
        "metadata foundation must not alter strict reads"
    );
    Ok(())
}

#[test]
fn integrity_owner_rejects_cross_registry_bound_root() -> Result<()> {
    use crate::service::{ProjectLease, data_scope, registry::ServiceRegistry};
    use airk_core::service::ProjectRegistration;
    let temporary = tempfile::tempdir()?;
    let base = temporary.path().canonicalize()?;
    let (data, source, control, other) = (
        base.join("data"),
        base.join("source"),
        base.join("control"),
        base.join("other"),
    );
    for path in [&data, &source, &control, &other] {
        fs::create_dir(path)?;
    }
    let namespace = Incarnation::from_bytes([31; 16]);
    let registration = ProjectRegistration::new(
        source.to_str().unwrap().into(),
        data.to_str().unwrap().into(),
        "fixture".into(),
    )?;
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    registry.register(&registration)?;
    let bound = data_scope::bind(&data, &control, namespace)?;
    let collection = Collection::initialize(
        &data,
        &registration.root,
        "fixture",
        Incarnation::from_bytes([32; 16]),
    )?;
    let mut foreign = ProjectLease::acquire(&other, registration.binding)?;
    assert!(registry.admit_worker(&mut foreign).is_err());
    assert!(
        collection
            .integrity_owner(&registry, &foreign, &bound)
            .is_err()
    );
    Ok(())
}

type IntegrityFixture<Scratch = tempfile::TempDir> = (
    Scratch,
    Collection,
    crate::service::registry::ServiceRegistry,
    crate::service::data_scope::BoundDataRoot,
    crate::service::ProjectLease,
    FileStore,
    crate::current::CurrentScope,
);
fn integrity_fixture() -> Result<IntegrityFixture> {
    use crate::service::{ProjectLease, data_scope, registry::ServiceRegistry};
    use airk_core::service::ProjectRegistration;
    let temporary = match std::env::var_os("AIRK_PRIVATE_CENSUS_BASE") {
        Some(base) => tempfile::Builder::new()
            .prefix("airk-census-fixture-")
            .tempdir_in(base)?,
        None => tempfile::tempdir()?,
    };
    let base = temporary.path().canonicalize()?;
    let (data, source, control) = (base.join("data"), base.join("source"), base.join("control"));
    for path in [&data, &source, &control] {
        fs::create_dir(path)?;
    }
    let namespace = Incarnation::from_bytes([51; 16]);
    let registration = ProjectRegistration::new(
        source.to_str().unwrap().into(),
        data.to_str().unwrap().into(),
        "fixture".into(),
    )?;
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    registry.register(&registration)?;
    let bound = data_scope::bind(&data, &control, namespace)?;
    let slot = Incarnation::from_bytes([52; 16]);
    let collection = Collection::initialize(&data, &registration.root, "fixture", slot)?;
    let store = collection.selected_store()?;
    initialize(&store, &registration.root, slot)?;
    let scope = store
        .current_owned_scope()?
        .context("fixture scope missing")?;
    let mut lease = ProjectLease::acquire(&control, registration.binding)?;
    registry.admit_worker(&mut lease)?;
    Ok((temporary, collection, registry, bound, lease, store, scope))
}

/// The look at the selected publication sees a slot switch between its two
/// readings of the slot, and refuses at once where it would have to wait.
#[test]
fn a_look_at_the_selected_publication_notices_a_switch_and_never_waits() -> Result<()> {
    let (_temporary, collection, _registry, _bound, _lease, store, scope) = integrity_fixture()?;
    let published = store.current_read(&scope)?.token()?;
    assert_eq!(collection.look_at_selected(|| ())?, Some(published));

    // A busy manifest lock is tried once.
    let replacing = acquire_file(&collection.directory, "manifest.lock")?;
    let mut attempts = 0;
    let acquire = || {
        attempts += 1;
        super::super::acquire_shared_file(&collection.directory, "manifest.lock")
    };
    let refused = collection
        .look_with(acquire, || panic!("no slot was read"))
        .expect_err("a replacement holds the manifest");
    assert_eq!(attempts, 1);
    assert!(matches!(
        refused.downcast_ref(),
        Some(std::fs::TryLockError::WouldBlock)
    ));
    drop(replacing);

    // So is a busy database. An ordinary reader would wait five seconds.
    let database = store.directory().join(crate::index::DATABASE_FILE);
    let owner = rusqlite::Connection::open(&database)?;
    owner.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE;")?;
    let began = Instant::now();
    let refused = collection
        .look_at_selected(|| ())
        .expect_err("the database is held");
    assert!(
        began.elapsed() < Duration::from_secs(4),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(
        refused
            .downcast_ref::<rusqlite::Error>()
            .and_then(|error| error.sqlite_error_code()),
        Some(rusqlite::ErrorCode::DatabaseBusy)
    );
    owner.execute_batch("ROLLBACK;")?;
    drop(owner);

    // The switch after the first reading. The old slot still answers.
    let mut manifest = collection.manifest()?;
    let slot = Incarnation::from_bytes([0x5a; 16]);
    fs::create_dir(collection.slot(slot))?;
    manifest.active = slot;
    manifest.epoch += 1;
    let seen = collection.look_at_selected(|| {
        write(&collection, "active.json", &manifest).expect("the look holds no lock");
    })?;
    assert_eq!(seen, None);
    Ok(())
}

#[test]
fn integrity_replacement_preserves_damage_and_refuses_retired_head() -> Result<()> {
    let (_temporary, collection, registry, bound, lease, old, scope) = integrity_fixture()?;
    let read = old.current_read(&scope)?;
    let token = read.token()?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    owner.record_damage(&read, token.digest, 100)?;
    let recovery_before = super::integrity::verify::test_seed_recovery_receipt(
        &collection,
        read.head(),
        registry.incarnation()?,
        lease.identity().0,
    )?;
    drop(read);
    let next = Incarnation::from_bytes([53; 16]);
    let mut replacement = collection.begin_replacement(next, Sha256Digest::from_bytes([54; 32]))?;
    initialize(&replacement.store(), &scope.root, next)?;
    replacement.commit(Some(token), settings_digest(&old, &scope.root)?)?;
    drop(replacement);
    // Retained old bytes remain readable through their original strict scope,
    // but cannot overwrite selected-incarnation metadata.
    let retired = old.current_read(&scope)?;
    assert!(owner.anchor(&retired).is_err());
    drop(retired);
    let selected = collection.selected_store()?;
    let new_scope = selected
        .current_owned_scope()?
        .context("replacement scope missing")?;
    let read = selected.current_read(&new_scope)?;
    let state = owner.anchor(&read)?;
    assert_eq!(state.head.scope.incarnation, next);
    assert_eq!(state.known_damage.len(), 1);
    assert_eq!(state.known_damage[0].incarnation, scope.incarnation);
    assert_eq!(state.known_damage[0].component, token.digest);
    assert_eq!(
        fs::read(collection.directory.join("integrity-recovery.json"))?,
        recovery_before,
        "replacement relabeled or removed historical recovery metadata"
    );
    Ok(())
}

#[test]
fn integrity_abandoned_replacement_recovery_keeps_original_observation() -> Result<()> {
    let (_temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    let read = store.current_read(&scope)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let state = owner.record_damage(&read, read.token()?.digest, 200)?;
    let recovery_before = super::integrity::verify::test_seed_recovery_receipt(
        &collection,
        read.head(),
        registry.incarnation()?,
        lease.identity().0,
    )?;
    drop(read);
    let receipt = fs::read(collection.directory.join("integrity-observation.json"))?;
    let replacement = collection.begin_replacement(
        Incarnation::from_bytes([55; 16]),
        Sha256Digest::from_bytes([56; 32]),
    )?;
    // Simulate a process dying after durable replacement intent / slot creation.
    drop(replacement);
    collection.recover_abandoned_replacement()?;
    assert_eq!(
        fs::read(collection.directory.join("integrity-observation.json"))?,
        receipt
    );
    let read = store.current_read(&scope)?;
    assert_eq!(owner.anchor(&read)?.known_damage, state.known_damage);
    assert_eq!(
        fs::read(collection.directory.join("integrity-recovery.json"))?,
        recovery_before,
        "abandoned-replacement recovery erased owned recovery metadata"
    );
    Ok(())
}

#[test]
fn integrity_scratch_recovery_and_malformed_record_never_clear_damage() -> Result<()> {
    let (_temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    let read = store.current_read(&scope)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    owner.record_damage(&read, read.token()?.digest, 300)?;
    let path = collection.directory.join("integrity-observation.json");
    let before = fs::read(&path)?;
    let owned = collection.directory.join(".service-metadata-owned-crash");
    let unknown = collection
        .directory
        .join(".service-metadata-unrelated-crash");
    fs::write(&owned, &before)?;
    fs::write(&unknown, b"preserve unrelated partial bytes")?;
    collection.recover_abandoned_replacement()?;
    assert!(!owned.exists());
    assert_eq!(fs::read(&unknown)?, b"preserve unrelated partial bytes");
    assert_eq!(fs::read(&path)?, before);
    // A malformed durable record is not interpreted as missing/clean.
    fs::write(&path, b"{}")?;
    assert!(owner.anchor(&read).is_err());
    assert_eq!(fs::read(&path)?, b"{}");
    fs::write(&path, &before)?;
    assert_eq!(owner.anchor(&read)?.known_damage.len(), 1);
    Ok(())
}

#[test]
fn integrity_quota_refusal_preserves_the_last_durable_damage_receipt() -> Result<()> {
    let (_temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    let read = store.current_read(&scope)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    owner.record_damage(&read, read.token()?.digest, 600)?;
    let path = collection.directory.join("integrity-observation.json");
    let before = fs::read(&path)?;
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    let original = quota.policy()?;
    let status = quota.status()?;
    let mut full = original.clone();
    full.root_bytes = status
        .used_bytes
        .checked_add(status.reserved_bytes)
        .context("quota overflow")?;
    quota.configure(full)?;
    let refused = owner.record_damage(&read, Sha256Digest::from_bytes([98; 32]), 601);
    quota.configure(original)?;
    assert!(refused.is_err());
    assert_eq!(fs::read(&path)?, before);
    assert_eq!(owner.anchor(&read)?.known_damage.len(), 1);
    Ok(())
}

#[test]
fn integrity_live_owner_refuses_epoch_removal_and_namespace_replacement() -> Result<()> {
    let (temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    let read = store.current_read(&scope)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    owner.record_damage(&read, read.token()?.digest, 900)?;
    let path = collection.directory.join("integrity-observation.json");
    let before = fs::read(&path)?;
    // Fault injection is confined to this fixture's registry. It models stale
    // epochs and namespace replacement independently of caller cached objects.
    let db = rusqlite::Connection::open(temporary.path().join("control/service-1.4.sqlite3"))?;
    let binding = lease.identity().0.to_string();
    db.execute(
        "UPDATE projects SET epoch=epoch+1 WHERE binding=?1",
        [&binding],
    )?;
    assert!(owner.anchor(&read).is_err());
    db.execute(
        "UPDATE projects SET epoch=epoch-1,registered=0,paused=1 WHERE binding=?1",
        [&binding],
    )?;
    assert!(owner.anchor(&read).is_err());
    // Re-registration alone does not recreate a matching admitted generation.
    db.execute(
        "UPDATE projects SET registered=1,paused=0,epoch=epoch+1 WHERE binding=?1",
        [&binding],
    )?;
    assert!(owner.anchor(&read).is_err());
    db.execute(
        "UPDATE projects SET epoch=epoch-1 WHERE binding=?1",
        [&binding],
    )?;
    db.execute(
        "UPDATE service_meta SET incarnation=?1 WHERE id=1",
        [Incarnation::from_bytes([59; 16]).to_string()],
    )?;
    assert!(owner.anchor(&read).is_err());
    assert_eq!(fs::read(path)?, before);
    Ok(())
}

#[test]
fn integrity_foreign_imported_receipt_is_preserved_and_never_adopted() -> Result<()> {
    let (_temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    let read = store.current_read(&scope)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    owner.record_damage(&read, read.token()?.digest, 950)?;
    let path = collection.directory.join("integrity-observation.json");
    let mut imported: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    imported["owner"] = serde_json::to_value(Sha256Digest::from_bytes([60; 32]))?;
    // Keep canonical typed serialization so rejection is binding, not encoding.
    let typed: super::integrity::IntegrityObservation = serde_json::from_value(imported)?;
    let copied = serde_json::to_vec(&typed)?;
    fs::write(&path, &copied)?;
    assert!(owner.anchor(&read).is_err());
    assert_eq!(fs::read(path)?, copied);
    assert!(
        read.token().is_ok(),
        "observation receipt must not gate strict evidence reads"
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires AIRK_PRIVATE_CENSUS_BASE on positively protected local Linux ancestry"]
fn integrity_census_resumes_bounded_pages_and_requires_complete_live_owner() -> Result<()> {
    use super::integrity::census::{CensusOutcome, CensusUnknown};
    use std::os::unix::fs::PermissionsExt;
    ensure!(
        std::env::var_os("AIRK_PRIVATE_CENSUS_BASE").is_some(),
        "explicit private census qualification base required"
    );
    let (_temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    // Fixture-only security preparation. Production census never rewrites mode/ACL.
    fn restrict(path: &Path) -> Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        ensure!(
            !metadata.file_type().is_symlink(),
            "unexpected fixture link"
        );
        fs::set_permissions(
            path,
            fs::Permissions::from_mode(if metadata.is_dir() { 0o700 } else { 0o600 }),
        )?;
        if metadata.is_dir() {
            for entry in fs::read_dir(path)? {
                restrict(&entry?.path())?;
            }
        }
        Ok(())
    }
    restrict(store.directory())?;
    let read = store.current_read(&scope)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let mut writer = store.lock()?;
    let mut census = owner.begin_census(&read, &mut writer)?;
    assert!(matches!(census.step(1)?, CensusOutcome::Pending { .. }));
    super::integrity::census::test_invalidate(&census)?;
    assert_eq!(
        census.step(1)?,
        CensusOutcome::Ineligible(CensusUnknown::NamespaceChanged)
    );
    drop(census);
    let mut census = owner.begin_census(&read, &mut writer)?;
    let mut ended = false;
    for _ in 0..100_100 {
        match census.step(1)? {
            CensusOutcome::Pending { .. } => (),
            CensusOutcome::Observed { .. } => {
                ended = true;
                break;
            }
            other => anyhow::bail!("private fixture did not establish census evidence: {other:?}"),
        }
    }
    assert!(ended, "bounded census did not finish actual enumeration");
    let proof = census.into_owner_private()?;
    proof.check()?;
    let observed = proof.record()?;
    assert!(matches!(
        observed.privacy,
        super::integrity::PrivacyEligibility::OwnerCensus { version: 1, .. }
    ));
    assert_eq!(
        observed.physical_audit,
        super::integrity::PhysicalAudit::Unknown
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn integrity_relative_census_open_refuses_symlink_traversal() -> Result<()> {
    // Root-relative openat is tested directly: no namespace or privacy proof is
    // inferred from success, and this fixture need not have private ancestry.
    use std::os::unix::fs::symlink;
    let temporary = tempfile::tempdir()?;
    let root = fs::File::open(temporary.path())?;
    fs::create_dir(temporary.path().join("real"))?;
    symlink("real", temporary.path().join("redirect"))?;
    assert!(
        super::integrity::census::test_open_child(&root, std::ffi::OsStr::new("redirect")).is_err()
    );
    assert!(super::integrity::census::test_open_child(&root, std::ffi::OsStr::new("real")).is_ok());
    Ok(())
}

#[test]
fn plain_resource_staging_leaves_census_and_publication_intact_until_commit() -> Result<()> {
    let (_temporary, collection, _registry, _bound, _lease, store, scope) = integrity_fixture()?;
    let writer = store.lock()?;
    assert!(store.lock().is_err());
    let other = FileStore::new(collection.slot(Incarnation::from_bytes([63; 16])));
    assert!(
        other.lock().is_err(),
        "physical slots share the collection writer lock"
    );
    let before = store.current_read(&scope)?;
    let payload = b"owned resource fixture";
    let mut stage = store.plain_stage(&writer)?;
    let initial = writer.census_mutation_epoch();
    stage.publish(
        PlainPublication {
            changes: vec![],
            resources: vec![PlainResource {
                key: "scan-work".into(),
                body: Some(payload.to_vec()),
            }],
            configuration: None,
            recount: false,
        },
        None,
        &Default::default(),
    )?;
    assert_eq!(writer.census_mutation_epoch(), initial);
    let during = store.current_read(&scope)?;
    assert_eq!(during.token()?, before.token()?);
    assert!(during.resource(&store, "scan-work")?.is_none());
    let token = stage.commit()?;
    let after = store.current_read(&scope)?;
    assert_eq!(after.token()?, token);
    assert_eq!(
        after.resource(&store, "scan-work")?.as_deref(),
        Some(payload.as_slice())
    );
    assert!(before.resource(&store, "scan-work")?.is_none());
    assert!(!store.directory().join("current-resources").try_exists()?);
    Ok(())
}

/// The receipts are replaced beside open readers of the selection, but not
/// while another slot is switched in, and not by two threads at once: each of
/// them keeps what the others recorded.
#[test]
fn integrity_receipts_exclude_a_switch_and_each_other_but_no_reader() -> Result<()> {
    use crate::service::registry::ServiceRegistry;
    let (_temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let read = store.current_read(&scope)?;
    let switching = acquire_file(&collection.directory, "manifest.lock")?;
    let refused = owner.anchor(&read).err().context("a switch excludes it")?;
    assert!(refused.is::<SelectionContention>(), "{refused:#}");
    drop(switching);
    let reading = super::super::acquire_shared_file(&collection.directory, "manifest.lock")?;
    owner.anchor(&read)?;

    let control = Path::new(&collection.owner.data_root).with_file_name("control");
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|threads| -> Result<()> {
        let recording: Vec<_> = (0u8..8)
            .map(|n| {
                let (collection, bound, lease) = (&collection, &bound, &lease);
                let (store, scope, control, start) = (&store, &scope, &control, &start);
                threads.spawn(move || -> Result<()> {
                    let registry = ServiceRegistry::open_saved(control)?;
                    let owner = collection.integrity_owner(&registry, lease, bound)?;
                    let read = store.current_read(scope)?;
                    start.wait();
                    // This registry is read-only, so that only the receipt of
                    // the collection can keep the record.
                    let error = owner
                        .record_damage(&read, Sha256Digest::from_bytes([n; 32]), u64::from(n))
                        .err()
                        .context("a read-only registry keeps no veto")?;
                    ensure!(
                        format!("{error:#}").contains("collection damage receipt was persisted"),
                        error
                    );
                    Ok(())
                })
            })
            .collect();
        recording
            .into_iter()
            .try_for_each(|thread| thread.join().expect("a recording thread"))
    })?;
    drop(reading);
    assert_eq!(owner.anchor(&read)?.known_damage.len(), 8);
    Ok(())
}

#[test]
fn integrity_damage_capacity_refuses_without_evicting_old_detections() -> Result<()> {
    let (_temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    let read = store.current_read(&scope)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    for n in 0u8..32 {
        owner.record_damage(&read, Sha256Digest::from_bytes([n; 32]), 400 + u64::from(n))?;
    }
    let path = collection.directory.join("integrity-observation.json");
    let before = fs::read(&path)?;
    assert!(
        owner
            .record_damage(&read, Sha256Digest::from_bytes([99; 32]), 500)
            .is_err()
    );
    assert_eq!(fs::read(&path)?, before);
    assert_eq!(owner.anchor(&read)?.known_damage.len(), 32);
    // Duplicate detection at capacity still preserves the first observation.
    assert_eq!(
        owner
            .record_damage(&read, Sha256Digest::from_bytes([1; 32]), 999)?
            .known_damage[1]
            .observed_unix_ms,
        401
    );
    Ok(())
}

#[test]
fn purge_refuses_a_hard_linked_retired_usage_lock_before_removing_files() -> Result<()> {
    check_retired_usage_link(|foreign, lock| fs::hard_link(foreign, lock), "hard-linked")
}

#[cfg(unix)]
#[test]
fn purge_refuses_a_symbolic_retired_usage_lock_before_removing_files() -> Result<()> {
    check_retired_usage_link(
        |foreign, lock| std::os::unix::fs::symlink(foreign, lock),
        "linked",
    )
}

fn check_retired_usage_link(
    link: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
    refusal: &str,
) -> Result<()> {
    let (temporary, collection, registry, _bound, lease, store, scope) = integrity_fixture()?;
    let registration = registry.get(lease.identity().0)?.registration;
    let foreign = temporary.path().join("foreign-lock");
    let lock = collection.directory.join("usage.lock");
    let ledger = collection.directory.join("usage.sqlite3");
    let owner = collection.directory.join("service-owner.json");
    let scratch = collection.directory.join(".service-metadata-owned-test");
    let source = Path::new(&registration.root).join("original.txt");
    let owner_bytes = fs::read(&owner)?;
    fs::write(&scratch, &owner_bytes)?;
    fs::write(&source, b"original source")?;
    fs::write(&foreign, b"foreign bytes")?;
    fs::write(&ledger, b"retained ledger")?;
    let publication = store.current_read(&scope)?.token()?;
    link(&foreign, &lock)?;

    let error = Collection::purge_removed_turn(&registration, &lease)
        .expect_err("linked retired usage metadata was admitted");
    assert!(error.to_string().contains(refusal), "{error:#}");
    assert!(fs::symlink_metadata(&lock).is_ok());
    assert_eq!(fs::read(&foreign)?, b"foreign bytes");
    assert_eq!(fs::read(&source)?, b"original source");
    assert_eq!(fs::read(&ledger)?, b"retained ledger");
    assert_eq!(fs::read(&owner)?, owner_bytes);
    assert_eq!(fs::read(&scratch)?, owner_bytes);
    assert_eq!(store.current_read(&scope)?.token()?, publication);

    fs::remove_file(&lock)?;
    fs::write(&lock, b"retired lock")?;
    for _ in 0..8 {
        if Collection::purge_removed_turn(&registration, &lease)? {
            assert!(!collection.directory.try_exists()?);
            assert_eq!(fs::read(&foreign)?, b"foreign bytes");
            assert_eq!(fs::read(&source)?, b"original source");
            return Ok(());
        }
    }
    anyhow::bail!("the owned purge did not settle after replacing the link")
}

#[test]
fn integrity_sidecar_does_not_strand_owned_purge_or_certify_full_reset() -> Result<()> {
    let (_temporary, collection, registry, bound, lease, store, scope) = integrity_fixture()?;
    let registration = registry.get(lease.identity().0)?.registration;
    fs::write(
        Path::new(&registration.root).join("source-must-stay.txt"),
        b"original source",
    )?;
    let read = store.current_read(&scope)?;
    collection
        .integrity_owner(&registry, &lease, &bound)?
        .record_damage(&read, read.token()?.digest, 800)?;
    super::integrity::verify::test_seed_recovery_receipt(
        &collection,
        read.head(),
        registry.incarnation()?,
        lease.identity().0,
    )?;
    drop(read);
    // Exercise the actual owned deletion adapter. Request/registration transition
    // is covered by existing unregistration tests, not synthesized here.
    let mut complete = false;
    for _ in 0..8 {
        if Collection::purge_removed_turn(&registration, &lease)? {
            complete = true;
            break;
        }
    }
    assert!(complete, "new metadata name stranded owning removal");
    assert!(!collection.directory.exists());
    assert_eq!(
        fs::read(Path::new(&registration.root).join("source-must-stay.txt"))?,
        b"original source"
    );
    let reset_slot = Incarnation::from_bytes([57; 16]);
    let reset = Collection::initialize(
        Path::new(&registration.data_root),
        &registration.root,
        "fixture",
        reset_slot,
    )?;
    let reset_store = reset.selected_store()?;
    initialize(&reset_store, &registration.root, reset_slot)?;
    let reset_scope = reset_store
        .current_owned_scope()?
        .context("reset scope missing")?;
    let read = reset_store.current_read(&reset_scope)?;
    let state = reset
        .integrity_owner(&registry, &lease, &bound)?
        .anchor(&read)?;
    assert!(
        state.known_damage.is_empty(),
        "only explicit full derived-state destruction removes old receipt"
    );
    assert_eq!(
        state.physical_audit,
        super::integrity::PhysicalAudit::Unknown
    );
    assert_eq!(
        state.basis,
        super::integrity::PublicationBasis::RetainedHeadMetadataAnchor
    );
    assert_eq!(state.head.scope.incarnation, reset_slot);
    Ok(())
}

#[test]
fn native_metadata_enrollment_requires_exact_writer_and_never_promotes_unknown_audit() -> Result<()>
{
    let (temporary, collection, registry, bound, lease, store, _scope) = integrity_fixture()?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let writer = store.lock()?;
    let state = owner
        .enroll_native_metadata(&writer)?
        .context("settled native head missing")?;
    assert_eq!(
        state.physical_audit,
        super::integrity::PhysicalAudit::Unknown
    );
    assert_eq!(
        state.privacy,
        super::integrity::PrivacyEligibility::PlatformEvidenceUnavailable
    );
    assert_eq!(
        state.basis,
        super::integrity::PublicationBasis::RetainedHeadMetadataAnchor
    );
    let before = fs::read(collection.directory.join("integrity-observation.json"))?;
    let foreign = FileStore::new(temporary.path().join("foreign-writer"));
    let foreign_writer = foreign.lock()?;
    assert!(owner.enroll_native_metadata(&foreign_writer).is_err());
    assert_eq!(
        fs::read(collection.directory.join("integrity-observation.json"))?,
        before
    );
    Ok(())
}

#[test]
fn verify_continuation_survives_worker_restart_without_refreshing_audit_age() -> Result<()> {
    use crate::service::{ProjectLease, data_scope, registry::ServiceRegistry};
    use airk_core::service::{JobKind, JobOutcome, ProjectRegistration, RequestKey};
    fn claim(
        registry: &mut ServiceRegistry,
        lease: &ProjectLease,
        nonce: u8,
    ) -> Result<Sha256Digest> {
        let (namespace, epoch) = registry.request_epoch()?;
        let key = RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        };
        let job = registry.enqueue(lease.identity().0, namespace, &key, JobKind::Verify)?;
        Ok(registry
            .claim_job_id(lease, job.id)?
            .context("Verify not claimed")?
            .id)
    }
    let temporary = tempfile::tempdir()?;
    let base = temporary.path().canonicalize()?;
    let (data, source, control) = (base.join("data"), base.join("source"), base.join("control"));
    for path in [&data, &source, &control] {
        fs::create_dir(path)?;
    }
    let namespace = Incarnation::from_bytes([81; 16]);
    let slot = Incarnation::from_bytes([82; 16]);
    let registration = ProjectRegistration::new(
        source.to_str().unwrap().into(),
        data.to_str().unwrap().into(),
        "fixture".into(),
    )?;
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    registry.register(&registration)?;
    let bound = data_scope::bind(&data, &control, namespace)?;
    let collection = Collection::initialize(&data, &registration.root, "fixture", slot)?;
    let store = collection.selected_store()?;
    initialize(&store, &registration.root, slot)?;
    let scope = store
        .current_owned_scope()?
        .context("fixture scope missing")?;
    let read = store.current_read(&scope)?;
    let mut lease = ProjectLease::acquire(&control, registration.binding)?;
    registry.admit_worker(&mut lease)?;
    let job = claim(&mut registry, &lease, 83)?;
    let before = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        // Verify never keeps a reader from the selection: this one stays all along.
        let reading = super::super::acquire_shared_file(&collection.directory, "manifest.lock")?;
        owner.anchor(&read)?;
        drop(read);
        let mut writer = store.lock()?;
        assert!(
            owner
                .verify_turn(
                    &mut writer,
                    Sha256Digest::from_bytes([99; 32]),
                    1,
                    1 << 20,
                    99,
                    || Ok(())
                )
                .is_err(),
            "physical work needs an exact durable job admission"
        );
        let first = owner.verify_turn(&mut writer, job, 1, 1 << 20, 100, || Ok(()))?;
        drop(reading);
        assert!(first.progress.complete());
        assert!(!first.blocked_large);
        serde_json::to_value(&first.progress)?
    };
    drop(lease);
    let mut lease = ProjectLease::acquire(&control, registration.binding)?;
    registry.admit_worker(&mut lease)?;
    registry.recover_jobs(&lease)?;
    assert_eq!(
        registry
            .claim_job_id(&lease, job)?
            .context("recovered Verify not claimed")?
            .id,
        job
    );
    let resumed_complete = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        let resumed = owner.verify_turn(&mut writer, job, 1, 1 << 20, 200, || Ok(()))?;
        assert!(resumed.progress.complete());
        let after = serde_json::to_value(&resumed.progress)?;
        assert_eq!(
            before["lexical_observed_unix_ms"],
            after["lexical_observed_unix_ms"]
        );
        assert_eq!(before["through_unix_ms"], after["through_unix_ms"]);
        assert_eq!(after["lexical_observed_unix_ms"], 100);
        let read = store.current_read(&scope)?;
        let anchor = owner.anchor(&read)?;
        assert_eq!(
            anchor.physical_audit,
            super::integrity::PhysicalAudit::Unknown
        );
        assert!(
            anchor
                .verify
                .context("saved Verify progress missing")?
                .complete()
        );
        resumed
            .completed
            .context("resumed physical completion proof missing")?
    };
    assert!(
        registry
            .complete_job(&lease, job, JobOutcome::Succeeded { revision: None })
            .is_err(),
        "generic success cannot settle audit"
    );
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        job,
        JobOutcome::Succeeded {
            revision: Some(resumed_complete.revision()?),
        },
        201,
        None,
        Some(crate::service::registry::AuditEvidence::Complete(
            &resumed_complete,
        )),
    )?;
    assert!(registry.integrity_audit_veto(&lease)?.is_none());
    let fresh_job = claim(&mut registry, &lease, 84)?;
    let fresh_complete = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        let fresh = owner.verify_turn(&mut writer, fresh_job, 1, 1 << 20, 300, || Ok(()))?;
        assert_eq!(
            serde_json::to_value(&fresh.progress)?["lexical_observed_unix_ms"],
            300,
            "new explicit Verify job must not silently reuse prior completed audit"
        );
        fresh
            .completed
            .context("fresh physical completion proof missing")?
    };
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        fresh_job,
        JobOutcome::Succeeded {
            revision: Some(fresh_complete.revision()?),
        },
        301,
        None,
        Some(crate::service::registry::AuditEvidence::Complete(
            &fresh_complete,
        )),
    )?;
    let canceled_job = claim(&mut registry, &lease, 85)?;
    let drained = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        let checkpoints = std::cell::Cell::new(0);
        let canceled = owner
            .verify_turn(&mut writer, canceled_job, 1, 1 << 20, 400, || {
                checkpoints.set(checkpoints.get() + 1);
                anyhow::ensure!(
                    checkpoints.get() != 3,
                    "injected job cancellation after lexical component"
                );
                Ok(())
            })
            .err()
            .context("audit should have canceled")?;
        crate::service::registry::AuditDrainProof::from_error(&canceled)
            .context("drained cancellation proof missing")?
    };
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        canceled_job,
        JobOutcome::Canceled,
        401,
        None,
        Some(crate::service::registry::AuditEvidence::Drained(&drained)),
    )?;
    assert!(
        registry.integrity_audit_veto(&lease)?.is_none(),
        "safely drained partial audit must not poison normal restart"
    );
    drop(lease);
    let mut lease = ProjectLease::acquire(&control, registration.binding)?;
    registry.admit_worker(&mut lease)?;
    assert_eq!(
        registry.integrity_audit_state(&lease)?,
        crate::service::registry::IntegrityAuditState::Clear
    );
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let read = store.current_read(&scope)?;
    let anchor = owner.anchor(&read)?;
    assert_eq!(
        anchor.physical_audit,
        super::integrity::PhysicalAudit::Unknown
    );
    let partial = serde_json::to_value(anchor.verify.context("partial audit missing")?)?;
    assert_eq!(partial["lexical_observed_unix_ms"], 400);
    assert_eq!(
        partial["objects_complete"], false,
        "cancel did not certify unvisited retained objects"
    );
    let incomplete_job = claim(&mut registry, &lease, 86)?;
    let clean_turn = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        owner.verify_turn(&mut writer, incomplete_job, 1, 1 << 20, 500, || Ok(()))?
    };
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        incomplete_job,
        JobOutcome::Failed {
            code: "integrity_coverage_incomplete".into(),
        },
        501,
        None,
        clean_turn
            .drained
            .as_ref()
            .map(crate::service::registry::AuditEvidence::Drained),
    )?;
    assert!(
        registry.integrity_audit_veto(&lease)?.is_none(),
        "cleanly settled incomplete coverage is not known damage"
    );
    let failed_job = claim(&mut registry, &lease, 87)?;
    registry.complete_job(
        &lease,
        failed_job,
        JobOutcome::Failed {
            code: "unresolved_audit".into(),
        },
    )?;
    let replacement_job = claim(&mut registry, &lease, 88)?;
    let replacement_turn = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        owner.verify_turn(&mut writer, replacement_job, 1, 1 << 20, 600, || Ok(()))?
    };
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        replacement_job,
        JobOutcome::Failed {
            code: "integrity_coverage_incomplete".into(),
        },
        601,
        None,
        replacement_turn
            .drained
            .as_ref()
            .map(crate::service::registry::AuditEvidence::Drained),
    )?;
    assert_eq!(
        registry.integrity_audit_veto(&lease)?,
        Some(replacement_job),
        "partial drain cannot heal an inherited unresolved audit"
    );
    Ok(())
}

#[test]
fn approved_physical_repair_claim_and_success_require_actual_guard_and_component_proof()
-> Result<()> {
    use crate::service::registry::{AuditEvidence, IntegrityAuditState};
    use airk_core::{
        service::{JobKind, JobOutcome, JobState, RequestKey, WorkerIdentity},
        service_inspection::{IndexState, InspectionSnapshot, SourceState},
        service_maintenance::{RepairOperation, RepairRequest, RepairSelection},
    };
    let (_temp, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let project = lease.identity().0;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let engine = Sha256Digest::from_bytes([91; 32]);
    let plan = registry.create_maintenance_plan(
        namespace,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([92; 16]),
        },
        &RepairRequest {
            selection: RepairSelection::Selected(vec![project]),
            operation: RepairOperation::Verify,
        },
        1000,
        engine,
    )?;
    registry.advance_maintenance_plans(1100)?;
    let inspect = registry
        .claim_job(&lease)?
        .context("plan inspection missing")?;
    assert_eq!(inspect.kind, JobKind::PlanInspect);
    let token = store.current_read(&scope)?.token()?;
    let revision = airk_core::identity::RevisionToken {
        incarnation: token.incarnation,
        generation: token.sequence,
        revision: token.digest,
    };
    let snapshot = InspectionSnapshot {
        schema: airk_core::service_inspection::InspectionSchema::V2,
        quota_policy_digest: None,
        project,
        incarnation: scope.incarnation,
        publication: Some(revision),
        settings_digest: Some(engine),
        index_state: IndexState::Ready,
        source_state: SourceState::Available,
        recovery_required: Some(false),
        indexed_files: Some(0),
        index_detail: None,
        configured_retained_profile: None,
        published_retained_profile: None,
        discovery: None,
        failure: None,
        storage: None,
    };
    registry.record_inspection(
        &lease,
        WorkerIdentity {
            service: namespace,
            worker: Incarnation::from_bytes([93; 16]),
            project,
            fencing_generation: inspect.fencing_generation,
        },
        inspect.id,
        1200,
        &snapshot,
    )?;
    registry.complete_job_at(
        &lease,
        inspect.id,
        JobOutcome::Succeeded {
            revision: Some(revision),
        },
        1300,
    )?;
    let ready = registry.maintenance_plan(plan.id)?;
    registry.approve_maintenance_plan(
        plan.id,
        ready.preview_digest.context("preview missing")?,
        false,
        1400,
    )?;
    registry.advance_maintenance_plans(1500)?;
    let queued = registry
        .pending_job_observation(project)?
        .context("physical Repair missing")?;
    assert_eq!(queued.kind, JobKind::Repair);
    registry.refuse_physical_repair_guard_for_test(true)?;
    assert!(registry.claim_job_id(&lease, queued.id).is_err());
    assert_eq!(registry.job(queued.id)?.state, JobState::Pending);
    registry.refuse_physical_repair_guard_for_test(false)?;
    let claimed = registry
        .claim_job_id(&lease, queued.id)?
        .context("physical Repair not claimed")?;
    assert_eq!(
        registry.integrity_audit_state(&lease)?,
        IntegrityAuditState::LiveAudit { job: claimed.id }
    );
    assert!(
        registry
            .complete_job(
                &lease,
                claimed.id,
                JobOutcome::Succeeded {
                    revision: Some(revision)
                }
            )
            .is_err()
    );
    let complete = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let read = store.current_read(&scope)?;
        owner.anchor(&read)?;
        drop(read);
        let mut writer = store.lock()?;
        let turn = owner.verify_turn(&mut writer, claimed.id, 1, 1 << 20, 1600, || Ok(()))?;
        assert!(turn.progress.complete());
        turn.completed
            .context("physical completion proof missing")?
    };
    let wrong = airk_core::identity::RevisionToken {
        revision: engine,
        ..complete.revision()?
    };
    assert!(
        registry
            .complete_job_with_maintenance_and_audit_at(
                &lease,
                claimed.id,
                JobOutcome::Succeeded {
                    revision: Some(wrong)
                },
                1700,
                None,
                Some(AuditEvidence::Complete(&complete))
            )
            .is_err()
    );
    assert_eq!(registry.job(claimed.id)?.state, JobState::Running);
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        claimed.id,
        JobOutcome::Succeeded {
            revision: Some(complete.revision()?),
        },
        1800,
        None,
        Some(AuditEvidence::Complete(&complete)),
    )?;
    assert_eq!(
        registry.integrity_audit_state(&lease)?,
        IntegrityAuditState::Clear
    );
    assert_eq!(registry.maintenance_plan(plan.id)?.counts.succeeded, 1);
    Ok(())
}

fn audit_retained_input(
    store: &FileStore,
    writer: &crate::WriterLock,
    quota: &Quota,
    scope: &CurrentScope,
    path: &str,
    text: &str,
) -> Result<crate::current::CapturedInput> {
    use airk_core::extraction::{ExtractionPayload, ExtractionProfile, LocalChunk, LocalSpan};
    use sha2::{Digest, Sha256};
    let profile = ExtractionProfile {
        contract_version: 1,
        adapter_id: "text".into(),
        adapter_version: "audit-fixture/1".into(),
        language: "text".into(),
        dialect: None,
        grammar_identity: None,
        mapping_version: 1,
        chunk_version: 3,
        options: Default::default(),
        configuration_inputs: Default::default(),
    };
    let payload = ExtractionPayload {
        semantic_projection: Default::default(),
        continuity_coverage: Default::default(),
        contract_version: 1,
        extraction_method: "utf8".into(),
        parse_status: "plain".into(),
        provenance: vec![],
        text: text.into(),
        syntax_identities: vec![],
        facts: vec![],
        chunks: vec![LocalChunk {
            span: LocalSpan {
                start: 0,
                end: text.len(),
            },
            start_line: 1,
            end_line: 1,
            location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
            region: None,
        }],
        regions: vec![],
        relationships: vec![],
        continuity: vec![],
        diagnostics: vec![],
        partial: false,
    };
    let artifact = airk_core::binding::bind_payload(
        &payload,
        &profile,
        airk_core::binding::ArtifactBinding {
            path,
            source_hash: Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into()),
            source_bytes: text.len(),
        },
    )?;
    let reservation = quota.reserve(&scope.collection, 1 << 20)?;
    let artifact = store.retain_payload_with_budget_owned(
        writer,
        &artifact,
        &payload,
        &profile,
        Some(text.as_bytes()),
        Some(&reservation),
    )?;
    Ok(crate::current::CapturedInput::new(artifact))
}
fn publish_audit_input(
    store: &FileStore,
    writer: &crate::WriterLock,
    scope: &CurrentScope,
    input: crate::current::CapturedInput,
) -> Result<PlainCommit> {
    let read = store.plain_read()?;
    let file = projection_fixture_inventory(scope, &input, read.sequence() + 1)?;
    let captured = read.captured(&input.artifact)?;
    drop(read);
    store.plain_writer(writer)?.publish(PlainPublication {
        changes: vec![PlainChange::Upsert(Box::new(PlainUpsert {
            input,
            file,
            captured,
        }))],
        resources: vec![],
        configuration: None,
        recount: false,
    })
}

#[test]
fn real_retained_pages_release_writer_admit_query_and_reclaim_same_job_with_original_dates()
-> Result<()> {
    use crate::service::{
        ProjectLease, data_scope,
        registry::{AuditEvidence, ServiceRegistry},
    };
    use airk_core::service::{JobKind, JobOutcome, RequestKey};
    let (temporary, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    {
        let writer = store.lock()?;
        for (path, text) in [
            ("a.txt", "first retained body"),
            ("b.txt", "second retained body"),
        ] {
            let input = audit_retained_input(&store, &writer, &quota, &scope, path, text)?;
            publish_audit_input(&store, &writer, &scope, input)?;
        }
    }
    assert_eq!(
        store
            .current_read(&scope)?
            .lookup_paths(crate::current::postings::Lookup::Files, "", None, 3)?
            .paths
            .len(),
        2
    );
    let project = lease.identity().0;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let job = registry.enqueue(
        project,
        namespace,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([97; 16]),
        },
        JobKind::Verify,
    )?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("Verify not claimed")?;
    let before = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let read = store.current_read(&scope)?;
        owner.anchor(&read)?;
        drop(read);
        let mut writer = store.lock()?;
        let (go, queued) = std::sync::mpsc::sync_channel(1);
        let (done, admitted) = std::sync::mpsc::sync_channel(1);
        let query_store = store.clone();
        let query_scope = scope.clone();
        let query = std::thread::spawn(move || -> Result<()> {
            queued.recv_timeout(Duration::from_secs(10))?;
            let read = query_store.current_read(&query_scope)?;
            assert!(read.artifact("b.txt")?.is_some());
            done.send(read.token()?)?;
            Ok(())
        });
        let calls = std::cell::Cell::new(0);
        let first_result = owner.verify_turn(&mut writer, job.id, 1, 1 << 20, 100, || {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                // The audit already owns its actual CurrentRead and writer.
                go.send(())?;
                admitted.recv_timeout(Duration::from_secs(10))?;
            }
            Ok(())
        });
        drop(go);
        let query_result = query
            .join()
            .map_err(|_| anyhow::anyhow!("actual query fixture panicked"));
        let first = first_result?;
        query_result??;
        assert!(!first.progress.complete());
        assert_eq!(first.verified_files, 1);
        assert!(first.completed.is_none());
        let progress = serde_json::to_value(&first.progress)?;
        assert_eq!(progress["checked_files"], 1);
        assert_eq!(progress["after"], "a.txt");
        drop(writer);
        let next_store = store.clone();
        std::thread::spawn(move || -> Result<()> {
            let _writer = next_store.lock()?;
            Ok(())
        })
        .join()
        .map_err(|_| anyhow::anyhow!("writer release fixture panicked"))??;
        progress
    };
    drop(lease);
    drop(registry);
    let control = temporary.path().canonicalize()?.join("control");
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    let mut lease = ProjectLease::acquire(&control, project)?;
    registry.admit_worker(&mut lease)?;
    registry.recover_jobs(&lease)?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("same durable job not reclaimed")?;
    let bound = data_scope::bind(Path::new(&collection.owner.data_root), &control, namespace)?;
    let complete = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        let last = owner.verify_turn(&mut writer, job.id, 1, 1 << 20, 200, || Ok(()))?;
        let after = serde_json::to_value(&last.progress)?;
        assert!(last.progress.complete());
        assert_eq!(last.verified_files, 1);
        assert_eq!(after["checked_files"], 2);
        assert_eq!(after["started_unix_ms"], before["started_unix_ms"]);
        assert_eq!(
            after["lexical_observed_unix_ms"],
            before["lexical_observed_unix_ms"]
        );
        assert!(after["checked_bytes"].as_u64() > before["checked_bytes"].as_u64());
        assert!(last.work_complete());
        assert!(!last.projection_coverage_complete());
        last.completed
            .context("physically verified plain publication lacks completion")?
    };
    let revision = complete.revision()?;
    assert_eq!(
        revision.revision,
        store.current_read(&scope)?.token()?.digest
    );
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        job.id,
        JobOutcome::Succeeded {
            revision: Some(revision),
        },
        201,
        None,
        Some(AuditEvidence::Complete(&complete)),
    )?;
    assert!(registry.integrity_audit_veto(&lease)?.is_none());
    Ok(())
}

#[test]
fn verify_projection_coverage_is_separate_dated_and_failed_source_does_not_advance() -> Result<()> {
    use airk_core::service::{JobKind, JobOutcome, RequestKey};
    fn claim(
        registry: &mut crate::service::registry::ServiceRegistry,
        lease: &crate::service::ProjectLease,
        nonce: u8,
    ) -> Result<Sha256Digest> {
        let (namespace, epoch) = registry.request_epoch()?;
        let job = registry.enqueue(
            lease.identity().0,
            namespace,
            &RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([nonce; 16]),
            },
            JobKind::Verify,
        )?;
        Ok(registry
            .claim_job_id(lease, job.id)?
            .context("Verify not claimed")?
            .id)
    }
    let (temporary, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let compact = projection_fixture_artifact(&store, &scope, Vec::new())?;
    let writer = store.lock()?;
    publish_audit_input(
        &store,
        &writer,
        &scope,
        crate::current::CapturedInput::new(compact.clone()),
    )?;
    drop(writer);
    {
        let read = store.current_read(&scope)?;
        collection
            .integrity_owner(&registry, &lease, &bound)?
            .anchor(&read)?;
    }
    let job = claim(&mut registry, &lease, 111)?;
    let first = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        owner.verify_turn(&mut writer, job, 1, 1 << 20, 101, || Ok(()))?
    };
    assert!(first.progress.complete());
    assert!(first.work_complete());
    let physical = first
        .completed
        .as_ref()
        .context("plain Verify completion missing")?;
    assert_eq!(
        physical.revision()?.revision,
        store.current_read(&scope)?.token()?.digest
    );
    let retained = first
        .retained_completed
        .as_ref()
        .context("actual declared retained-data proof absent")?;
    assert_eq!(retained.observation().checked_files, 1);
    assert_eq!(retained.observation().native_facts.missing_files, 1);
    registry.record_retained_audit(&lease, retained)?;
    assert_eq!(
        registry.integrity_audit_veto(&lease)?,
        Some(job),
        "recording an observation cleared the audit guard"
    );
    let observed = serde_json::to_value(registry.retained_audit_observation(lease.identity().0)?)?;
    let control_path = temporary
        .path()
        .canonicalize()?
        .join("control/service-1.4.sqlite3");
    let recorded_bytes = fs::read(&control_path)?;
    let coverage = first
        .progress
        .projection_coverage()
        .context("projection coverage absent")?;
    assert_eq!(coverage.scalars.missing_files, 1);
    assert_eq!(coverage.scalars.checked_files, 0);
    assert_eq!(coverage.scalars.first_observed_unix_ms, None);
    assert_eq!(coverage.native_facts.missing_files, 1);
    assert_eq!(coverage.native_facts.checked_files, 0);
    assert_eq!(coverage.native_facts.first_observed_unix_ms, None);
    assert!(
        !coverage.complete_coverage(),
        "legacy scalar absence became qualified coverage"
    );
    let resumed = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        owner.verify_turn(&mut writer, job, 1, 1 << 20, 202, || Ok(()))?
    };
    assert_eq!(
        serde_json::to_value(first.progress.projection_coverage())?,
        serde_json::to_value(resumed.progress.projection_coverage())?
    );
    let retained_again = resumed
        .retained_completed
        .as_ref()
        .context("resumed retained-data proof absent")?;
    assert_eq!(
        serde_json::to_value(Some(retained_again.observation()))?,
        observed,
        "reconstructing complete evidence refreshed physical dates"
    );
    registry.record_retained_audit(&lease, retained_again)?;
    assert_eq!(
        fs::read(&control_path)?,
        recorded_bytes,
        "unchanged observation rewrote control state"
    );
    let proof = resumed
        .completed
        .as_ref()
        .context("resumed plain Verify completion missing")?;
    assert_eq!(proof.revision()?, physical.revision()?);
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        job,
        JobOutcome::Succeeded {
            revision: Some(proof.revision()?),
        },
        203,
        None,
        Some(crate::service::registry::AuditEvidence::Complete(proof)),
    )?;
    assert!(
        registry.integrity_audit_veto(&lease)?.is_none(),
        "verified plain publication left a healthy owner under veto"
    );
    let failed_job = claim(&mut registry, &lease, 112)?;
    let digest: Sha256Digest = compact
        .retained
        .context("fixture payload missing")?
        .object
        .parse()?;
    let database = rusqlite::Connection::open(store.directory().join(crate::index::DATABASE_FILE))?;
    let args = [digest.as_bytes().as_slice()];
    let original: Vec<u8> =
        database.query_row("SELECT body FROM payloads WHERE digest=?1", args, |row| {
            row.get(0)
        })?;
    assert_eq!(
        database.execute(
            "UPDATE payloads SET body = zeroblob(length(body)) WHERE digest=?1",
            args
        )?,
        1
    );
    {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        assert!(
            owner
                .verify_turn(&mut writer, failed_job, 1, 1 << 20, 303, || Ok(()))
                .is_err()
        );
    }
    assert_eq!(
        database.execute(
            "UPDATE payloads SET body=?1 WHERE digest=?2",
            (original, args[0])
        )?,
        1
    );
    assert_eq!(registry.integrity_audit_veto(&lease)?, Some(failed_job));
    let read = store.current_read(&scope)?;
    let saved = collection
        .integrity_owner(&registry, &lease, &bound)?
        .anchor(&read)?
        .verify
        .context("failed progress missing")?;
    assert!(saved.requires_repair());
    let coverage = integrity::verify::test_projection_progress(&collection)?;
    assert_eq!(coverage.visited_files, 0);
    assert_eq!(coverage.after, None);
    assert_eq!(coverage.native_facts.first_observed_unix_ms, None);
    Ok(())
}

fn projection_fixture_artifact(
    store: &crate::FileStore,
    scope: &crate::current::CurrentScope,
    facts: Vec<airk_core::extraction::LocalFact>,
) -> Result<airk_core::Artifact> {
    use airk_core::extraction::{ExtractionPayload, ExtractionProfile, LocalChunk, LocalSpan};
    use sha2::{Digest, Sha256};
    let profile = ExtractionProfile {
        contract_version: 1,
        adapter_id: "text".into(),
        adapter_version: "projection-test/1".into(),
        language: "text".into(),
        dialect: None,
        grammar_identity: None,
        mapping_version: 1,
        chunk_version: 3,
        options: Default::default(),
        configuration_inputs: Default::default(),
    };
    let source_len = facts
        .iter()
        .map(|fact| fact.span.end)
        .max()
        .unwrap_or(4)
        .max(4);
    let text = "body".repeat(source_len.div_ceil(4));
    let payload = ExtractionPayload {
        semantic_projection: Default::default(),
        continuity_coverage: Default::default(),
        contract_version: 1,
        extraction_method: "utf8".into(),
        parse_status: "plain".into(),
        provenance: Vec::new(),
        text: text.clone(),
        syntax_identities: facts
            .iter()
            .filter_map(|fact| {
                fact.code
                    .as_ref()
                    .map(|code| airk_core::extraction::LocalSyntaxIdentity {
                        id: code.syntax_id,
                        span: fact.span.clone(),
                        syntax_kind: fact.syntax_kind.clone(),
                        region: None,
                    })
            })
            .collect(),
        facts,
        chunks: vec![LocalChunk {
            span: LocalSpan {
                start: 0,
                end: text.len(),
            },
            start_line: 1,
            end_line: 1,
            location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
            region: None,
        }],
        regions: Vec::new(),
        relationships: Vec::new(),
        continuity: Vec::new(),
        diagnostics: Vec::new(),
        partial: false,
    };
    let artifact = airk_core::binding::bind_payload(
        &payload,
        &profile,
        airk_core::binding::ArtifactBinding {
            path: "one.txt",
            source_hash: Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into()),
            source_bytes: text.len(),
        },
    )?;
    let quota = Quota::open_service(store.managed_path()?.root)?;
    let reservation = quota.reserve(&scope.collection, 1 << 20)?;
    let compact = store.retain_payload_with_budget(
        &artifact,
        &payload,
        &profile,
        Some(text.as_bytes()),
        Some(&reservation),
    )?;
    Ok(compact)
}

fn projection_fixture_inventory(
    scope: &CurrentScope,
    input: &crate::current::CapturedInput,
    sequence: u64,
) -> Result<airk_core::publication::InventoryFile> {
    use sha2::{Digest, Sha256};
    let artifact = &input.artifact;
    let retained = artifact.retained.as_ref().unwrap();
    let digest = Sha256::digest(artifact.path.as_bytes());
    let mut id = [0; 16];
    id.copy_from_slice(&digest[..16]);
    Ok(airk_core::publication::InventoryFile {
        continuity: Vec::new(),
        continuity_coverage: Default::default(),
        state: airk_core::changes::FileState {
            artifact_id: airk_core::identity::ArtifactId::from_bytes(id),
            stamps: airk_core::changes::FileStamps {
                first_generation: 1,
                path_generation: sequence,
                content_generation: sequence,
                evidence_generation: sequence,
            },
            source_hash: artifact.content_hash.parse()?,
            profile_id: retained.profile.as_ref().unwrap().identity()?,
            payload_digest: retained.object.parse()?,
            evidence_digest: Sha256Digest::from_bytes([49; 32]),
            root: scope.root.clone(),
            path: artifact.path.clone(),
        },
        source_bytes: artifact.bytes,
        payload_bytes: retained.object_bytes,
        extracted_bytes: retained.extracted_bytes,
        chunks: retained.chunks,
        indexed_lines: 1,
        facts: retained.facts,
        raw_source: true,
        language: artifact.language.clone(),
        extraction_method: artifact.extraction_method.clone(),
        parse_status: artifact.parse_status.clone(),
    })
}

#[test]
fn verify_audits_authoritative_analysis_even_when_optional_import_pages_are_absent() -> Result<()> {
    use airk_core::service::{JobKind, RequestKey};

    let (_temporary, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let quota = Quota::open_service(store.managed_path()?.root)?;
    let writer = store.lock()?;
    let input = audit_retained_input(
        &store,
        &writer,
        &quota,
        &scope,
        "one.txt",
        "authoritative analysis",
    )?;
    let hash = input.artifact.content_hash.clone();
    publish_audit_input(&store, &writer, &scope, input)?;
    let analysis = crate::current::analysis::AnalysisEvidence {
        manifest: airk_core::AnalysisManifest {
            version: 1,
            root: scope.root.clone(),
            collection: scope.collection.clone(),
            extractor_version: "fixture/1".into(),
            source_hashes: [("one.txt".into(), hash)].into(),
            build_inputs: Default::default(),
            producer: "plain-import-fixture".into(),
            producer_version: "1".into(),
            index_sha256: None,
        },
        facts: vec![],
        relationships: vec![],
    };
    let bytes = analysis.canonical_bytes()?;
    store.plain_writer(&writer)?.publish(PlainPublication {
        changes: vec![],
        resources: vec![PlainResource {
            key: "analysis".into(),
            body: Some(bytes.clone()),
        }],
        configuration: None,
        recount: false,
    })?;
    drop(writer);
    let read = store.current_read(&scope)?;
    assert_eq!(read.resource(&store, "analysis")?, Some(bytes));
    assert!(read.imported_projection(&store)?.is_none());
    collection
        .integrity_owner(&registry, &lease, &bound)?
        .anchor(&read)?;
    drop(read);

    let valid = registry.enqueue_internal(
        lease.identity().0,
        registry.incarnation()?,
        JobKind::Verify,
        Incarnation::from_bytes([177; 16]),
    )?;
    registry
        .claim_job_id(&lease, valid.id)?
        .context("initial analysis audit not admitted")?;
    let proof = {
        #[cfg(windows)]
        use crate::current::analysis::analysis_read_count;
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        #[cfg(windows)]
        let before = analysis_read_count();
        let initial = owner.verify_turn(&mut writer, valid.id, 1, 1 << 20, 100, || Ok(()))?;
        assert!(initial.work_complete());
        #[cfg(windows)]
        assert_eq!(analysis_read_count() - before, 1);
        let path = collection.directory.join("integrity-projection.json");
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        assert_eq!(
            saved["progress"]["imported"]["authoritative_first_unix_ms"],
            100
        );
        assert_eq!(
            saved["progress"]["imported"]["authoritative_through_unix_ms"],
            100
        );
        #[cfg(windows)]
        let before = analysis_read_count();
        let resumed = owner.verify_turn(&mut writer, valid.id, 1, 1 << 20, 150, || Ok(()))?;
        #[cfg(windows)]
        assert_eq!(analysis_read_count() - before, 0);
        assert_eq!(
            serde_json::to_value(resumed.progress.projection_coverage())?,
            serde_json::to_value(initial.progress.projection_coverage())?,
        );
        let current: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        assert_eq!(current, saved);
        resumed
            .completed
            .context("physical proof of authoritative analysis")?
    };
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        valid.id,
        airk_core::service::JobOutcome::Succeeded {
            revision: Some(proof.revision()?),
        },
        151,
        None,
        Some(crate::service::registry::AuditEvidence::Complete(&proof)),
    )?;
    assert!(registry.integrity_audit_veto(&lease)?.is_none());

    let database = rusqlite::Connection::open(store.directory().join(crate::index::DATABASE_FILE))?;
    assert_eq!(
        database.execute(
            "UPDATE resources SET body=?1 WHERE key='analysis'",
            [b"damaged".as_slice()]
        )?,
        1
    );
    let (namespace, epoch) = registry.request_epoch()?;
    let queued = registry.enqueue(
        lease.identity().0,
        namespace,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([174; 16]),
        },
        JobKind::Verify,
    )?;
    let job = registry
        .claim_job_id(&lease, queued.id)?
        .context("Verify not claimed")?
        .id;
    assert!(
        collection
            .integrity_owner(&registry, &lease, &bound)?
            .verify_turn(&mut store.lock()?, job, 1, 1 << 20, 100, || Ok(()))
            .is_err()
    );
    let saved: Vec<u8> = database.query_row(
        "SELECT body FROM resources WHERE key='analysis'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(saved, b"damaged");
    assert_eq!(registry.integrity_audit_veto(&lease)?, Some(job));
    Ok(())
}

fn verify_inputs_fixture(
    inputs: &[(&str, &str)],
) -> Result<(IntegrityFixture, airk_core::service::JobRecord)> {
    use airk_core::service::{JobKind, RequestKey};
    let (temporary, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    {
        let writer = store.lock()?;
        for (path, text) in inputs {
            let input = audit_retained_input(&store, &writer, &quota, &scope, path, text)?;
            publish_audit_input(&store, &writer, &scope, input)?;
        }
    }
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let job = registry.enqueue(
        lease.identity().0,
        namespace,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([109; 16]),
        },
        JobKind::Verify,
    )?;
    let claimed = registry
        .claim_job_id(&lease, job.id)?
        .context("Verify was not claimed")?;
    let read = store.current_read(&scope)?;
    collection
        .integrity_owner(&registry, &lease, &bound)?
        .anchor(&read)?;
    drop(read);
    Ok((
        (temporary, collection, registry, bound, lease, store, scope),
        claimed,
    ))
}

#[test]
fn verify_physical_retained_corruption_preserves_prior_cursor_and_revokes_clean_drain() -> Result<()>
{
    {
        let ((_temporary, collection, registry, bound, lease, store, scope), job) =
            verify_inputs_fixture(&[
                ("a.txt", "first retained input"),
                ("b.txt", "second retained input"),
            ])?;
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        let first = owner.verify_turn(&mut writer, job.id, 1, 1 << 20, 100, || Ok(()))?;
        assert_eq!(first.verified_files, 1);
        assert!(first.completed.is_none());
        let prior = serde_json::to_value(&first.progress)?;
        let artifact = store
            .current_read(&scope)?
            .artifact("b.txt")?
            .context("second artifact missing")?;
        let digest: Sha256Digest = artifact
            .retained
            .context("fixture payload missing")?
            .object
            .parse()?;
        let connection =
            rusqlite::Connection::open(store.directory().join(crate::index::DATABASE_FILE))?;
        assert_eq!(
            connection.execute(
                "UPDATE payloads SET body=zeroblob(length(body)) WHERE digest=?1",
                [digest.as_bytes().as_slice()],
            )?,
            1
        );
        drop(connection);
        let error = owner
            .verify_turn(&mut writer, job.id, 1, 1 << 20, 200, || Ok(()))
            .err()
            .context("physically changed retained object was accepted")?;
        assert!(
            error
                .downcast_ref::<crate::service::registry::AuditDrainProof>()
                .is_none()
        );
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(
            collection.directory.join("integrity-observation.json"),
        )?)?;
        assert_eq!(saved["verify"]["after"], prior["after"]);
        assert_eq!(saved["verify"]["checked_files"], prior["checked_files"]);
        assert_eq!(saved["verify"]["checked_bytes"], prior["checked_bytes"]);
        assert_eq!(saved["verify"]["unresolved"], true);
        assert_eq!(saved["verify"]["objects_complete"], false);
        assert!(bound.live_integrity().revoked());
        assert_eq!(registry.integrity_audit_veto(&lease)?, Some(job.id));
        assert!(
            crate::service::registry::AuditDrainProof::new(&registry, &lease, &bound, job.id)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn verify_physical_fts_corruption_refuses_lexical_completion_and_persists_uncertainty() -> Result<()>
{
    for omit_match in [false, true] {
        let ((_temporary, collection, registry, bound, lease, store, scope), job) =
            verify_inputs_fixture(&[("a.txt", "physical lexical retained input")])?;
        let pinned = store.current_read(&scope)?;
        let query = airk_core::SearchQuery {
            text: "lexical".into(),
            path_prefix: None,
            limit: 1,
            max_bytes: 4096,
        };
        assert_eq!(
            pinned.lexical_search(&query)?.values[0].citation.path,
            "a.txt"
        );
        {
            let connection =
                rusqlite::Connection::open(store.directory().join(crate::index::DATABASE_FILE))?;
            if omit_match {
                assert_eq!(
                    connection.execute(
                        "DELETE FROM fts WHERE rowid=(SELECT id FROM chunks LIMIT 1)",
                        []
                    )?,
                    1
                );
            } else {
                let (id, mut bytes): (i64, Vec<u8>) = connection.query_row(
                    "SELECT id,block FROM fts_data WHERE length(block)>0 ORDER BY id DESC LIMIT 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                bytes[0] ^= 0x80;
                assert_eq!(
                    connection.execute(
                        "UPDATE fts_data SET block=?1 WHERE id=?2",
                        rusqlite::params![bytes, id]
                    )?,
                    1
                );
            }
        }
        assert_eq!(
            pinned.lexical_search(&query)?.values[0].citation.path,
            "a.txt"
        );
        if omit_match {
            assert!(
                store
                    .current_read(&scope)?
                    .lexical_search(&query)?
                    .values
                    .is_empty()
            );
        }
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        let direct = store
            .current_read(&scope)?
            .verify_plain_snapshot(&store, &writer)
            .err()
            .context("FTS corruption fixture remained valid")?;
        let error = owner
            .verify_turn(&mut writer, job.id, 1, 1 << 20, 100, || Ok(()))
            .err()
            .context("Verify accepted physical FTS corruption")?;
        assert_eq!(format!("{error:#}"), format!("{direct:#}"));
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(
            collection.directory.join("integrity-observation.json"),
        )?)?;
        assert_eq!(saved["verify"]["checked_files"], 0);
        assert!(saved["verify"]["after"].is_null());
        assert!(saved["verify"]["lexical_observed_unix_ms"].is_null());
        assert_eq!(saved["verify"]["unresolved"], true);
        assert!(bound.live_integrity().revoked());
        assert_eq!(registry.integrity_audit_veto(&lease)?, Some(job.id));
        assert!(
            crate::service::registry::AuditDrainProof::new(&registry, &lease, &bound, job.id)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn verify_progress_quota_failure_preserves_prior_receipt_and_revokes_completion() -> Result<()> {
    let later = format!("{}.txt", "z".repeat(200));
    let text = "larger physical retained quota input\n".repeat(64);
    let ((_temporary, collection, registry, bound, lease, store, _scope), job) =
        verify_inputs_fixture(&[("a.txt", "first input"), (&later, &text)])?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let mut writer = store.lock()?;
    let first = owner.verify_turn(&mut writer, job.id, 1, 1 << 20, 100, || Ok(()))?;
    assert_eq!(first.verified_files, 1);
    assert!(first.completed.is_none());
    let receipt = collection.directory.join("integrity-observation.json");
    let before = fs::read(&receipt)?;
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    let original = quota.policy()?;
    let status = quota.status()?;
    let mut full = original.clone();
    full.root_bytes = status
        .used_bytes
        .checked_add(status.reserved_bytes)
        .context("quota overflow")?;
    quota.configure(full)?;
    let result = owner.verify_turn(&mut writer, job.id, 1, 1 << 20, 200, || Ok(()));
    quota.configure(original)?;
    let error = result
        .err()
        .context("Verify progress write unexpectedly fit exhausted quota")?;
    assert!(error.is::<crate::quota::QuotaPressure>(), "{error:#}");
    assert_eq!(fs::read(&receipt)?, before);
    assert!(registry.recorded_integrity_damage(&lease)?.is_empty());
    assert!(bound.live_integrity().revoked());
    assert_eq!(registry.integrity_audit_veto(&lease)?, Some(job.id));
    assert!(
        crate::service::registry::AuditDrainProof::new(&registry, &lease, &bound, job.id).is_err()
    );
    Ok(())
}

#[test]
fn verify_oversized_object_does_not_advance_and_larger_allowance_completes_same_job() -> Result<()>
{
    use crate::service::registry::AuditEvidence;
    use airk_core::service::JobOutcome;
    let text = "bounded retained input ".repeat(64);
    let ((_temporary, collection, mut registry, bound, lease, store, scope), job) =
        verify_inputs_fixture(&[("big.txt", &text)])?;
    let artifact = store
        .current_read(&scope)?
        .artifact("big.txt")?
        .context("large artifact missing")?;
    let bytes = artifact.bytes as u64
        + artifact
            .retained
            .as_ref()
            .context("large retained fixture missing")?
            .object_bytes as u64;
    ensure!(bytes > 1, "oversize fixture budget is empty");
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let mut writer = store.lock()?;
    for now in [100, 200] {
        let turn = owner.verify_turn(&mut writer, job.id, 1, bytes - 1, now, || Ok(()))?;
        assert!(turn.blocked_large);
        assert!(turn.blocked_input.is_some());
        assert_eq!(turn.verified_files, 0);
        assert!(!turn.progress.complete());
        assert!(turn.completed.is_none());
        let progress = serde_json::to_value(&turn.progress)?;
        assert_eq!(progress["checked_files"], 0);
        assert_eq!(progress["checked_bytes"], 0);
        assert!(progress["after"].is_null());
    }
    let complete = owner.verify_turn(&mut writer, job.id, 1, bytes, 300, || Ok(()))?;
    assert!(!complete.blocked_large);
    assert_eq!(complete.verified_files, 1);
    assert!(complete.progress.complete());
    assert!(!complete.projection_coverage_complete());
    let proof = complete
        .completed
        .context("plain publication lacked completion")?;
    let revision = proof.revision()?;
    assert_eq!(
        revision.revision,
        store.current_read(&scope)?.token()?.digest
    );
    drop(writer);
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        job.id,
        JobOutcome::Succeeded {
            revision: Some(revision),
        },
        301,
        None,
        Some(AuditEvidence::Complete(&proof)),
    )?;
    assert!(registry.integrity_audit_veto(&lease)?.is_none());
    assert!(!bound.live_integrity().revoked());
    Ok(())
}

#[test]
fn existing_native_selection_and_advisory_do_not_create_transient_writer_marker() -> Result<()> {
    let (_temp, collection, _registry, _bound, _lease, store, _scope) = integrity_fixture()?;
    assert!(!store.directory().join("writer.lock").exists());
    let selected = collection.select_existing_locked()?;
    let directory = selected.store.directory().canonicalize()?;
    drop(selected);
    let existing = store.existing_writer_exclusion()?;
    assert_eq!(existing.directory, directory);
    assert!(store.lock().is_err(), "real mutator must be excluded");
    assert!(!store.directory().join("writer.lock").exists());
    drop(existing);
    drop(store.lock()?);
    assert!(!store.directory().join("writer.lock").exists());
    Ok(())
}
#[test]
fn missing_existing_native_manifest_lock_is_not_repaired() -> Result<()> {
    let (_temp, collection, _registry, _bound, _lease, _store, _scope) = integrity_fixture()?;
    let path = collection.directory.join("manifest.lock");
    fs::remove_file(&path)?;
    assert!(collection.select_existing_locked().is_err());
    assert!(!path.exists());
    Ok(())
}
#[cfg(windows)]
#[test]
fn native_session_clean_reopen_and_inherited_active_are_distinct() -> Result<()> {
    let (_temp, collection, mut registry, bound, lease, _store, _scope) = native_state_fixture()?;
    let lease = std::sync::Arc::new(lease);
    let identity = airk_core::service::WorkerIdentity {
        service: registry.incarnation()?,
        worker: Incarnation::from_bytes([103; 16]),
        project: lease.identity().0,
        fencing_generation: lease.identity().1.unwrap(),
    };
    let session = collection.arm_native_owner(&mut registry, lease.clone(), &bound, identity)?;
    assert!(
        collection
            .arm_native_owner(&mut registry, lease.clone(), &bound, identity)
            .is_err(),
        "Active cannot be treated as clean absence"
    );
    session.settle_after_owned_drain(&mut registry)?;
    let second = collection.arm_native_owner(&mut registry, lease.clone(), &bound, identity)?;
    drop(second); // simulate unclean capability owner destruction, not clean settle.
    assert!(
        collection
            .arm_native_owner(&mut registry, lease, &bound, identity)
            .is_err()
    );
    Ok(())
}

// Actual producer layout: only the enclosing scratch has an explicit private ACL.
#[cfg(any(windows, target_os = "linux"))]
type NativeLayoutFixture = IntegrityFixture<airk_ipc::test_support::PrivateTempDir>;
#[cfg(target_os = "linux")]
fn native_default_boundary_fixture() -> Result<NativeLayoutFixture> {
    native_layout_fixture(false, initialize_legacy)
}
#[cfg(windows)]
fn native_state_fixture() -> Result<NativeLayoutFixture> {
    native_layout_fixture(true, initialize_legacy)
}
// Controlled lifecycle fixtures are not evidence of default-install eligibility.
#[cfg(any(windows, target_os = "linux"))]
fn native_layout_fixture(
    controlled_private: bool,
    initialize: fn(&FileStore, &str, Incarnation) -> Result<CurrentToken>,
) -> Result<NativeLayoutFixture> {
    use crate::service::{ProjectLease, data_scope, registry::ServiceRegistry};
    use airk_ipc::test_support::PrivateTempDir;
    #[cfg(windows)]
    let temporary = PrivateTempDir::new()?;
    #[cfg(target_os = "linux")]
    let temporary = match std::env::var_os("AIRK_PRIVATE_CENSUS_BASE") {
        Some(base) => PrivateTempDir::new_in(Path::new(&base))?,
        None => PrivateTempDir::new()?,
    };
    let base = temporary.path().canonicalize()?;
    let data = base.join("data");
    let source = base.join("source");
    let control = base.join("control");
    fs::create_dir(&source)?;
    fs::create_dir(&control)?;
    let namespace = Incarnation::from_bytes([111; 16]);
    let registration = airk_core::service::ProjectRegistration::new(
        source.to_str().unwrap().into(),
        data.to_str().unwrap().into(),
        "fixture".into(),
    )?;
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    registry.register(&registration)?;
    #[cfg(windows)]
    if controlled_private {
        crate::private_storage::test_private_root(&data)?;
    }
    #[cfg(not(windows))]
    ensure!(!controlled_private, "controlled fixture is Windows-only");
    let bound = data_scope::bind(&data, &control, namespace)?;
    let slot = Incarnation::from_bytes([112; 16]);
    let collection =
        Collection::initialize(&data, &registration.root, &registration.collection, slot)?;
    let store = collection.selected_store()?;
    initialize(&store, &registration.root, slot)?;
    let scope = store
        .current_owned_scope()?
        .context("default native scope missing")?;
    let mut lease = ProjectLease::acquire(&control, registration.binding)?;
    registry.admit_worker(&mut lease)?;
    Ok((temporary, collection, registry, bound, lease, store, scope))
}
#[cfg(target_os = "linux")]
fn assert_native_default_producer_boundary() -> Result<()> {
    let (_temp, collection, mut registry, bound, lease, store, scope) =
        native_default_boundary_fixture()?;
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    {
        let writer = store.lock()?;
        let input = audit_retained_input(
            &store,
            &writer,
            &quota,
            &scope,
            "default.txt",
            "ordinary retained default layout",
        )?;
        let mut current = store.current_write(&writer, &quota, &scope, 8 << 20)?;
        let token = current.head()?.token()?;
        current.commit_artifact(&token, "default.txt", Some(&input))?;
    }
    let lease = std::sync::Arc::new(lease);
    let identity = airk_core::service::WorkerIdentity {
        service: registry.incarnation()?,
        worker: Incarnation::from_bytes([113; 16]),
        project: lease.identity().0,
        fencing_generation: lease.identity().1.unwrap(),
    };
    let owner = collection.arm_native_owner(&mut registry, lease.clone(), &bound, identity)?;
    owner.settle_after_owned_drain(&mut registry)?;
    collection
        .arm_native_owner(&mut registry, lease, &bound, identity)?
        .settle_after_owned_drain(&mut registry)?;
    Ok(())
}
#[cfg(windows)]
#[test]
fn plain_native_owner_refuses_fast_path_and_preserves_strict_evidence() -> Result<()> {
    use crate::service::collection::integrity::native_owner::NativeBoundaryUnavailable;

    let (_temporary, collection, mut registry, bound, lease, store, scope) =
        native_layout_fixture(false, initialize)?;
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    let text = "retained strict reader evidence";
    let token = {
        let writer = store.lock()?;
        let input = audit_retained_input(&store, &writer, &quota, &scope, "default.txt", text)?;
        publish_audit_input(&store, &writer, &scope, input)?.token
    };
    let lease = std::sync::Arc::new(lease);
    let identity = airk_core::service::WorkerIdentity {
        service: registry.incarnation()?,
        worker: Incarnation::from_bytes([113; 16]),
        project: lease.identity().0,
        fencing_generation: lease.identity().1.unwrap(),
    };
    let error = collection
        .arm_native_owner(&mut registry, lease, &bound, identity)
        .err()
        .context("plain publication unexpectedly admitted a private owner")?;
    assert!(error.is::<NativeBoundaryUnavailable>(), "{error:#}");
    let strict = store.current_read(&scope)?;
    assert_eq!(strict.token()?, token);
    let artifact = strict
        .artifact("default.txt")?
        .context("strict artifact missing")?;
    assert_eq!(
        strict.read_retained_source(&artifact)?.as_slice(),
        text.as_bytes()
    );
    Ok(())
}
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires AIRK_PRIVATE_CENSUS_BASE under a real protected local user namespace, not shared /tmp"]
fn untouched_linux_bind_and_retained_producer_layout_qualifies_native_boundary() -> Result<()> {
    assert_native_default_producer_boundary()
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires AIRK_PRIVATE_CENSUS_BASE under protected user namespace; actual retained-fd root replacement"]
fn native_settlement_refuses_replaced_data_root_even_with_copied_clean_metadata() -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fn copy_owned(from: &Path, to: &Path) -> Result<()> {
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let target = to.join(entry.file_name());
            ensure!(
                !kind.is_symlink(),
                "owned replacement fixture refuses links"
            );
            if kind.is_dir() {
                copy_owned(&entry.path(), &target)?;
            } else {
                ensure!(
                    kind.is_file(),
                    "owned replacement fixture refuses special files"
                );
                fs::write(target, fs::read(entry.path())?)?;
            }
        }
        Ok(())
    }
    let (temporary, collection, mut registry, bound, lease, _store, _scope) =
        native_default_boundary_fixture()?;
    let lease = std::sync::Arc::new(lease);
    let identity = airk_core::service::WorkerIdentity {
        service: registry.incarnation()?,
        worker: Incarnation::from_bytes([115; 16]),
        project: lease.identity().0,
        fencing_generation: lease.identity().1.unwrap(),
    };
    let owner = collection.arm_native_owner(&mut registry, lease.clone(), &bound, identity)?;
    let root = Path::new(&collection.owner.data_root);
    let replacement = temporary.path().join("replacement");
    copy_owned(root, &replacement)?;
    fs::rename(root, temporary.path().join("retired-data"))?;
    fs::rename(replacement, root)?;
    let error = owner
        .settle_after_owned_drain(&mut registry)
        .expect_err("copied metadata cannot bless a replaced physical data root");
    assert!(format!("{error:#}").contains("native data root replaced"));
    assert!(
        collection
            .arm_native_owner(&mut registry, lease, &bound, identity)
            .is_err(),
        "failed clear must retain Active"
    );
    Ok(())
}
#[cfg(windows)]
#[test]
fn native_failed_clean_commit_leaves_active_and_public_reset_cannot_erase_it() -> Result<()> {
    let (_temp, collection, mut registry, bound, lease, _store, _scope) = native_state_fixture()?;
    let lease = std::sync::Arc::new(lease);
    let identity = airk_core::service::WorkerIdentity {
        service: registry.incarnation()?,
        worker: Incarnation::from_bytes([106; 16]),
        project: lease.identity().0,
        fencing_generation: lease.identity().1.unwrap(),
    };
    let owner = collection.arm_native_owner(&mut registry, lease.clone(), &bound, identity)?;
    let control = bound.native_control_root();
    let db = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
    db.execute_batch("CREATE TRIGGER reject_owner_clean BEFORE UPDATE ON service_recovery_budget WHEN NEW.scope LIKE 'owner_session:%' BEGIN SELECT RAISE(ABORT,'owned fixture clean failure'); END")?;
    assert!(owner.settle_after_owned_drain(&mut registry).is_err());
    db.execute_batch("DROP TRIGGER reject_owner_clean")?;
    assert!(
        registry
            .reset_recovery_budget(&format!("owner_session:{}", identity.project))
            .is_err()
    );
    assert!(
        collection
            .arm_native_owner(&mut registry, lease, &bound, identity)
            .is_err()
    );
    Ok(())
}

/// A plain collection cannot mint the retired private query capability. Seed an
/// inherited receipt so Verify and the registry can exercise their own boundaries.
#[cfg(windows)]
fn seed_plain_inherited_session(
    registry: &mut crate::service::registry::ServiceRegistry,
    lease: &ProjectLease,
    identity: airk_core::service::WorkerIdentity,
    head: CurrentToken,
) -> Result<()> {
    use crate::service::registry::owner_session::{
        EnrollmentBasis, OwnerSession, POLICY, SessionState,
    };
    let session = OwnerSession {
        version: 1,
        namespace: identity.service,
        project: identity.project,
        worker: identity.worker,
        epoch: identity.fencing_generation,
        nonce: identity.worker,
        incarnation: head.incarnation,
        root: Sha256Digest::from_bytes([17; 32]),
        selected: Sha256Digest::from_bytes([18; 32]),
        policy: POLICY,
        head,
        state: SessionState::Active,
        basis: EnrollmentBasis::LegacyMetadataUnknown,
    };
    registry.compare_owner_session(lease, None, &session)
}

#[cfg(windows)]
fn plain_recovery_epoch(
    registry: &crate::service::registry::ServiceRegistry,
    lease: &ProjectLease,
    identity: airk_core::service::WorkerIdentity,
    job: Sha256Digest,
    head: CurrentToken,
) -> Result<integrity::verify::RecoveryEpoch> {
    use integrity::verify::{NATIVE_RECOVERY_PROFILE, RecoveryContext, RecoveryEpoch};
    let (encoded, inherited) = registry
        .load_owner_session(lease)?
        .context("inherited session")?;
    let context = RecoveryContext {
        namespace: identity.service,
        project: identity.project,
        worker: identity.worker,
        worker_epoch: identity.fencing_generation,
        job,
        inherited: airk_core::identity::framed_digest(
            b"native-recovery-owner/1",
            &[&serde_json::to_vec(&encoded)?],
        ),
        head,
        root: inherited.root,
        selected: inherited.selected,
        profile: NATIVE_RECOVERY_PROFILE,
    };
    registry.require_recovery_epoch(lease, &context)?;
    Ok(RecoveryEpoch { context })
}

#[cfg(windows)]
fn settle_plain_recovery(
    registry: &mut crate::service::registry::ServiceRegistry,
    lease: &ProjectLease,
    identity: airk_core::service::WorkerIdentity,
    job: Sha256Digest,
    proof: &integrity::verify::EnabledComponentAuditProof,
) -> Result<()> {
    use crate::service::registry::owner_session::{EnrollmentBasis, SessionState};
    let (encoded, mut next) = registry
        .load_owner_session(lease)?
        .context("inherited session")?;
    next.worker = identity.worker;
    next.epoch = identity.fencing_generation;
    next.nonce = identity.worker;
    next.head = proof.exact_head().token()?;
    next.state = SessionState::Clean;
    next.basis = EnrollmentBasis::PhysicalVerify;
    registry.compare_recovered_owner_session(lease, &encoded, &next, job, proof)?;
    assert_eq!(
        registry
            .load_owner_session(lease)?
            .context("settled session")?
            .1,
        next
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn plain_integrity_damage_stores_fail_independently_and_preserve_active() -> Result<()> {
    use crate::service::registry::owner_session::{EnrollmentBasis, SessionState};
    use airk_core::service::WorkerIdentity;

    for (refuse_control, refuse_local, failure) in [
        (
            true,
            false,
            Some("control veto failed; collection damage receipt was persisted"),
        ),
        (
            false,
            true,
            Some("collection damage receipt failed; control veto was persisted"),
        ),
        (
            true,
            true,
            Some("neither damage store confirmed persistence"),
        ),
        (false, false, None),
    ] {
        let (_temp, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
        let read = store.current_read(&scope)?;
        let token = read.token()?;
        let worker = WorkerIdentity {
            service: registry.incarnation()?,
            project: lease.identity().0,
            worker: Incarnation::from_bytes([126; 16]),
            fencing_generation: lease.identity().1.context("worker epoch")?,
        };
        seed_plain_inherited_session(&mut registry, &lease, worker, token)?;
        let (before, mut clean) = registry
            .load_owner_session(&lease)?
            .context("active receipt")?;
        let receipt = collection.directory.join("integrity-observation.json");
        if refuse_local {
            fs::create_dir(&receipt)?;
        }
        if refuse_control {
            registry.test_refuse_integrity_damage(true)?;
        }
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let outcome = owner.record_damage(&read, token.digest, 101);
        if let Some(failure) = failure {
            let error = outcome.err().context("unexpected damage write success")?;
            assert!(format!("{error:#}").contains(failure), "{error:#}");
        } else {
            assert_eq!(outcome?.known_damage.len(), 1);
        }
        assert!(bound.live_integrity().revoked());
        assert_eq!(
            registry.recorded_integrity_damage(&lease)?.len(),
            usize::from(!refuse_control),
        );
        if !refuse_local {
            let state: integrity::IntegrityObservation = json(&receipt)?;
            assert_eq!(state.known_damage.len(), 1);
            assert_eq!(state.known_damage[0].component, token.digest);
        } else {
            assert!(receipt.is_dir());
            fs::remove_dir(&receipt)?;
        }
        if refuse_control {
            registry.test_refuse_integrity_damage(false)?;
        } else {
            clean.state = SessionState::Clean;
            clean.basis = EnrollmentBasis::OwnedDrain;
            assert!(
                registry
                    .compare_owner_session(&lease, Some(&before), &clean)
                    .is_err()
            );
        }
        assert_eq!(
            registry
                .load_owner_session(&lease)?
                .context("retained active")?
                .0,
            before
        );
        assert!(
            collection
                .arm_native_owner(&mut registry, lease.into(), &bound, worker)
                .is_err()
        );
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn native_unclean_session_requires_actual_exact_verify_complete_not_partial() -> Result<()> {
    use crate::service::registry::AuditEvidence;
    use airk_core::service::{JobKind, JobOutcome, RequestKey};
    let (_temp, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    // The retained file has no optional projection declaration.
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    {
        let writer = store.lock()?;
        let input = audit_retained_input(
            &store,
            &writer,
            &quota,
            &scope,
            "legacy.txt",
            "retained legacy input",
        )?;
        publish_audit_input(&store, &writer, &scope, input)?;
    }
    let lease = std::sync::Arc::new(lease);
    let identity = airk_core::service::WorkerIdentity {
        service: registry.incarnation()?,
        worker: Incarnation::from_bytes([104; 16]),
        project: lease.identity().0,
        fencing_generation: lease.identity().1.unwrap(),
    };
    let head = store.current_read(&scope)?.token()?;
    seed_plain_inherited_session(&mut registry, &lease, identity, head)?;
    assert!(
        collection
            .arm_native_owner(&mut registry, lease.clone(), &bound, identity)
            .is_err()
    );
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let job = registry.enqueue(
        identity.project,
        namespace,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([105; 16]),
        },
        JobKind::Verify,
    )?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("Verify not claimed")?;
    let optional = collection.directory.join("integrity-projection.json");
    fs::write(&optional, b"{")?;
    let proof = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let read = store.current_read(&scope)?;
        owner.anchor(&read)?;
        drop(read);
        let recovery_epoch = plain_recovery_epoch(&registry, &lease, identity, job.id, head)?;
        let mut writer = store.lock()?;
        assert!(
            owner
                .verify_recovery_turn(&mut writer, &recovery_epoch, 32, 64 << 20, 199, || Ok(()))
                .is_err(),
            "projected recovery ignored a malformed required continuation"
        );
        // A malformed owned continuation cannot confer coverage. This fixture
        // removes it explicitly to exercise a fresh actual-declared audit.
        fs::remove_file(&optional)?;
        let turn =
            owner
                .verify_recovery_turn(&mut writer, &recovery_epoch, 32, 64 << 20, 200, || Ok(()))?;
        assert!(
            turn.work_complete() && turn.recovery_completed.is_some(),
            "plain physical evidence did not cover the recovered head"
        );
        (
            turn.drained.context("actual baseline drain missing")?,
            turn.recovery_completed
                .context("actual fresh recovery coverage missing")?,
        )
    };
    settle_plain_recovery(&mut registry, &lease, identity, job.id, &proof.1)?;
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        job.id,
        JobOutcome::Failed {
            code: "integrity_coverage_incomplete".into(),
        },
        300,
        None,
        Some(AuditEvidence::Drained(&proof.0)),
    )?;

    let projection: serde_json::Value = serde_json::from_slice(&fs::read(&optional)?)?;
    assert_eq!(projection["version"], 4);
    assert_eq!(projection["progress"]["exhausted"], true);

    Ok(())
}

#[cfg(windows)]
#[test]
fn recovery_epoch_rechecks_behind_cursor_after_both_damage_stores_failed() -> Result<()> {
    use crate::service::{data_scope, registry::ServiceRegistry};
    use airk_core::service::{JobKind, RequestKey, WorkerIdentity};
    let (temporary, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    {
        let writer = store.lock()?;
        for (path, text) in [("a.txt", "first checked source"), ("b.txt", "later source")] {
            let input = audit_retained_input(&store, &writer, &quota, &scope, path, text)?;
            publish_audit_input(&store, &writer, &scope, input)?;
        }
    }
    let lease = std::sync::Arc::new(lease);
    let identity = WorkerIdentity {
        service: registry.incarnation()?,
        project: lease.identity().0,
        worker: Incarnation::from_bytes([111; 16]),
        fencing_generation: lease.identity().1.context("worker epoch")?,
    };
    let head = store.current_read(&scope)?.token()?;
    seed_plain_inherited_session(&mut registry, &lease, identity, head)?;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let job = registry.enqueue(
        identity.project,
        namespace,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([112; 16]),
        },
        JobKind::Verify,
    )?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("audit claim")?;
    let historical = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let read = store.current_read(&scope)?;
        owner.anchor(&read)?;
        drop(read);
        let mut writer = store.lock()?;
        let turn = owner.verify_turn(&mut writer, job.id, 1, 1 << 20, 100, || Ok(()))?;
        assert_eq!(turn.verified_files, 1);
        assert!(!turn.progress.complete());
        serde_json::to_value(&turn.progress)?
    };
    let receipt = collection.directory.join("integrity-observation.json");
    let saved = fs::read(&receipt)?;
    let component = {
        let read = store.current_read(&scope)?;
        let artifact = read.artifact("a.txt")?.context("first artifact")?;
        let digest: Sha256Digest = artifact
            .retained
            .context("fixture payload")?
            .object
            .parse()?;
        let database =
            rusqlite::Connection::open(store.directory().join(crate::index::DATABASE_FILE))?;
        assert_eq!(
            database.execute(
                "UPDATE payloads SET body=zeroblob(length(body)) WHERE digest=?1",
                [digest.as_bytes().as_slice()]
            )?,
            1
        );
        read.token()?.digest
    };
    // Both actual durable detection adapters fail. Active is the only reliable
    // surviving exposure marker; neither absence of damage nor old cursor is proof.
    registry.test_refuse_integrity_damage(true)?;
    fs::remove_file(&receipt)?;
    fs::create_dir(&receipt)?;
    {
        let read = store.current_read(&scope)?;
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let error = owner
            .record_damage(&read, component, 101)
            .err()
            .context("both stores unexpectedly succeeded")?;
        assert!(format!("{error:#}").contains("neither damage store confirmed persistence"));
    }
    fs::remove_dir(&receipt)?;
    fs::write(&receipt, &saved)?;
    registry.test_refuse_integrity_damage(false)?;
    assert!(registry.recorded_integrity_damage(&lease)?.is_empty());
    drop(lease);
    drop(registry);
    let control = temporary.path().canonicalize()?.join("control");
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    let mut lease = ProjectLease::acquire(&control, identity.project)?;
    registry.admit_worker(&mut lease)?;
    registry.recover_jobs(&lease)?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("same audit reclaimed")?;
    let bound = data_scope::bind(Path::new(&collection.owner.data_root), &control, namespace)?;
    let replacement = WorkerIdentity {
        worker: Incarnation::from_bytes([113; 16]),
        fencing_generation: lease.identity().1.context("new worker epoch")?,
        ..identity
    };
    let recovery = plain_recovery_epoch(&registry, &lease, replacement, job.id, head)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let mut writer = store.lock()?;
    assert!(
        owner
            .verify_recovery_turn(&mut writer, &recovery, 1, 1 << 20, 200, || Ok(()))
            .is_err(),
        "fresh recovery skipped damaged a.txt behind historical cursor"
    );
    let state: serde_json::Value = serde_json::from_slice(&fs::read(&receipt)?)?;
    assert_eq!(
        state["verify"], historical,
        "ordinary history was relabeled or erased"
    );
    let damage = integrity::KnownDamage {
        incarnation: scope.incarnation,
        component,
        observed_unix_ms: 200,
    };
    let mut expected: serde_json::Value = serde_json::from_slice(&saved)?;
    assert_eq!(expected["known_damage"], serde_json::json!([]));
    expected["worker_epoch"] = serde_json::json!(replacement.fencing_generation);
    expected["known_damage"] = serde_json::to_value([damage.clone()])?;
    let expected: integrity::IntegrityObservation = serde_json::from_value(expected)?;
    assert_eq!(fs::read(&receipt)?, serde_json::to_vec(&expected)?);
    assert_eq!(registry.recorded_integrity_damage(&lease)?, [damage]);
    let recovery: serde_json::Value = serde_json::from_slice(&fs::read(
        collection.directory.join("integrity-recovery.json"),
    )?)?;
    assert_eq!(recovery["progress"]["checked_files"], 0);
    assert!(recovery["progress"]["unresolved"].as_bool().unwrap());
    assert!(recovery.get("known_damage").is_none());
    Ok(())
}

#[cfg(windows)]
#[test]
fn recovery_second_admitted_epoch_restarts_required_pages_but_preserves_ordinary_history()
-> Result<()> {
    use crate::service::{
        data_scope,
        registry::{AuditEvidence, ServiceRegistry},
    };
    use airk_core::service::{JobKind, JobOutcome, RequestKey, WorkerIdentity};
    let (temporary, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    {
        let writer = store.lock()?;
        for (path, text) in [
            ("a.txt", "clean first source"),
            ("b.txt", "clean second source"),
        ] {
            let input = audit_retained_input(&store, &writer, &quota, &scope, path, text)?;
            publish_audit_input(&store, &writer, &scope, input)?;
        }
    }
    let lease = std::sync::Arc::new(lease);
    let identity = WorkerIdentity {
        service: registry.incarnation()?,
        project: lease.identity().0,
        worker: Incarnation::from_bytes([114; 16]),
        fencing_generation: lease.identity().1.context("epoch")?,
    };
    let head = store.current_read(&scope)?.token()?;
    seed_plain_inherited_session(&mut registry, &lease, identity, head)?;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let job = registry.enqueue(
        identity.project,
        namespace,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([115; 16]),
        },
        JobKind::Verify,
    )?;
    registry.claim_job_id(&lease, job.id)?.context("claim")?;
    let recovery = plain_recovery_epoch(&registry, &lease, identity, job.id, head)?;
    let history = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let read = store.current_read(&scope)?;
        owner.anchor(&read)?;
        drop(read);
        let mut writer = store.lock()?;
        let ordinary = owner.verify_turn(&mut writer, job.id, 1, 1 << 20, 100, || Ok(()))?;
        let partial =
            owner.verify_recovery_turn(&mut writer, &recovery, 1, 1 << 20, 200, || Ok(()))?;
        assert_eq!(partial.verified_files, 1);
        assert!(!partial.progress.complete());
        assert!(partial.recovery_completed.is_none());
        serde_json::to_value(ordinary.progress)?
    };
    drop(lease);
    drop(registry);
    let control = temporary.path().canonicalize()?.join("control");
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    let mut lease = ProjectLease::acquire(&control, identity.project)?;
    registry.admit_worker(&mut lease)?;
    registry.recover_jobs(&lease)?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("reclaimed")?;
    let lease = std::sync::Arc::new(lease);
    let bound = data_scope::bind(Path::new(&collection.owner.data_root), &control, namespace)?;
    let identity = WorkerIdentity {
        worker: Incarnation::from_bytes([116; 16]),
        fencing_generation: lease.identity().1.context("replacement epoch")?,
        ..identity
    };
    let replacement = plain_recovery_epoch(&registry, &lease, identity, job.id, head)?;
    let proofs = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        assert!(
            owner
                .verify_recovery_turn(&mut writer, &recovery, 1, 1 << 20, 299, || Ok(()))
                .is_err()
        );
        let fresh =
            owner.verify_recovery_turn(&mut writer, &replacement, 1, 1 << 20, 300, || Ok(()))?;
        assert_eq!(fresh.verified_files, 1);
        assert!(
            !fresh.progress.complete(),
            "old recovery page was promoted to new epoch"
        );
        let state = serde_json::to_value(&fresh.progress)?;
        assert_eq!(state["checked_files"], 1);
        assert_eq!(state["started_unix_ms"], 300);
        assert_eq!(state["lexical_observed_unix_ms"], 300);
        let finished =
            owner.verify_recovery_turn(&mut writer, &replacement, 1, 1 << 20, 301, || Ok(()))?;
        assert_eq!(finished.verified_files, 1);
        (
            finished.drained.context("baseline completion drain")?,
            finished
                .recovery_completed
                .context("fresh required completion")?,
        )
    };
    settle_plain_recovery(&mut registry, &lease, identity, job.id, &proofs.1)?;
    registry.complete_job_with_maintenance_and_audit_at(
        &lease,
        job.id,
        JobOutcome::Failed {
            code: "integrity_coverage_incomplete".into(),
        },
        302,
        None,
        Some(AuditEvidence::Drained(&proofs.0)),
    )?;
    let state: integrity::IntegrityObservation =
        json(&collection.directory.join("integrity-observation.json"))?;
    assert_eq!(
        serde_json::to_value(state.verify.context("history")?)?,
        history
    );

    Ok(())
}

#[cfg(windows)]
#[test]
fn recovery_clean_transaction_refuses_actual_late_durable_damage_without_erasing_active()
-> Result<()> {
    use crate::service::registry::owner_session::{EnrollmentBasis, SessionState};
    use airk_core::service::{JobKind, WorkerIdentity};
    let (_temp, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let lease = std::sync::Arc::new(lease);
    let identity = WorkerIdentity {
        service: registry.incarnation()?,
        project: lease.identity().0,
        worker: Incarnation::from_bytes([124; 16]),
        fencing_generation: lease.identity().1.context("epoch")?,
    };
    let head = store.current_read(&scope)?.token()?;
    seed_plain_inherited_session(&mut registry, &lease, identity, head)?;
    let job = registry.enqueue_internal(
        identity.project,
        identity.service,
        JobKind::Verify,
        Incarnation::from_bytes([125; 16]),
    )?;
    registry.claim_job_id(&lease, job.id)?.context("claim")?;
    let recovery = plain_recovery_epoch(&registry, &lease, identity, job.id, head)?;
    let (proof, token) = {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let read = store.current_read(&scope)?;
        let token = read.token()?;
        owner.anchor(&read)?;
        drop(read);
        let mut writer = store.lock()?;
        let turn =
            owner.verify_recovery_turn(&mut writer, &recovery, 1, 1 << 20, 100, || Ok(()))?;
        (
            turn.recovery_completed.context("actual physical proof")?,
            token,
        )
    };
    let before = registry.load_owner_session(&lease)?.context("active")?;
    let mut clean = before.1.clone();
    clean.state = SessionState::Clean;
    clean.basis = EnrollmentBasis::PhysicalVerify;
    // Exercise the SAME final conditional adapter after its physical/preflight
    // observation. This actual control writer deliberately does not revoke the
    // proof's live Arc, so only the transaction's durable reread can refuse it.
    registry.persist_integrity_damage(&lease, token.incarnation, token.digest, 101)?;
    assert!(
        registry
            .compare_recovered_owner_session(&lease, &before.0, &clean, job.id, &proof)
            .is_err()
    );
    assert_eq!(
        registry
            .load_owner_session(&lease)?
            .context("retained active")?
            .0,
        before.0
    );
    assert_eq!(registry.integrity_audit_veto(&lease)?, Some(job.id));
    assert_eq!(registry.recorded_integrity_damage(&lease)?.len(), 1);
    Ok(())
}

#[cfg(windows)]
#[test]
fn owned_recovery_receipt_separates_8192_cursor_from_31_sticky_records_and_preserves_admission()
-> Result<()> {
    use airk_core::service::{JobKind, WorkerIdentity};
    let (_temp, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    let lease = std::sync::Arc::new(lease);
    let identity = WorkerIdentity {
        service: registry.incarnation()?,
        project: lease.identity().0,
        worker: Incarnation::from_bytes([120; 16]),
        fencing_generation: lease.identity().1.context("epoch")?,
    };
    let head = store.current_read(&scope)?.token()?;
    seed_plain_inherited_session(&mut registry, &lease, identity, head)?;
    let job = registry.enqueue_internal(
        identity.project,
        identity.service,
        JobKind::Verify,
        Incarnation::from_bytes([121; 16]),
    )?;
    registry.claim_job_id(&lease, job.id)?.context("claim")?;
    {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let read = store.current_read(&scope)?;
        owner.anchor(&read)?;
        drop(read);
        let mut writer = store.lock()?;
        owner.verify_turn(&mut writer, job.id, 1, 1 << 20, 100, || Ok(()))?;
    }
    let ordinary_path = collection.directory.join("integrity-observation.json");
    let mut ordinary =
        serde_json::to_value(json::<integrity::IntegrityObservation>(&ordinary_path)?)?;
    ordinary["verify"]["after"] = serde_json::json!("a".repeat(8192));
    ordinary["verify"]["objects_complete"] = serde_json::json!(false);
    for field in [
        "started_unix_ms",
        "through_unix_ms",
        "checked_files",
        "checked_bytes",
        "lexical_observed_unix_ms",
    ] {
        ordinary["verify"][field] = serde_json::json!(u64::MAX);
    }
    ordinary["known_damage"] = serde_json::Value::Array((1u8..=31).map(|n| serde_json::json!({
        "incarnation": Incarnation::from_bytes([n;16]), "component": Sha256Digest::from_bytes([n;32]), "observed_unix_ms": u64::MAX
    })).collect());
    let ordinary: super::integrity::IntegrityObservation = serde_json::from_value(ordinary)?;
    let ordinary_bytes = serde_json::to_vec(&ordinary)?;
    assert!(
        ordinary_bytes.len() <= MAX_METADATA,
        "actual old fitting-receipt fixture exceeded preexisting cap: {}",
        ordinary_bytes.len()
    );
    write(&collection, "integrity-observation.json", &ordinary)?;
    let saved = fs::read(&ordinary_path)?;
    // Projection continuation has only one path even while a leaf is pending.
    // It cannot enlarge the already fitting ordinary 31-damage receipt.
    let read = store.current_read(&scope)?;
    let mut projected = integrity::verify::test_projection_receipt_value(
        &collection,
        read.head(),
        identity.service,
        job.id,
    )?;
    drop(read);
    projected["progress"]["after"] = serde_json::json!("a".repeat(8192));
    projected["progress"]["recent_observed_unix_ms"] = serde_json::json!(u64::MAX);
    projected["progress"]["recent_checked_bytes"] = serde_json::json!((16 << 20) + 65_536);
    projected["progress"]["pending"] = serde_json::json!({
        "scalars":true,"logical_certified_unix_ms":1,"next_page":0,
        "certificate":{"version":1,"manifest":Sha256Digest::from_bytes([1;32]),
            "file_metadata":Sha256Digest::from_bytes([2;32]),"source":Sha256Digest::from_bytes([3;32]),
            "payload":Sha256Digest::from_bytes([4;32]),"profile":Sha256Digest::from_bytes([5;32]),
            "facts":1,"pages":1},"physical_first_unix_ms":null,"physical_through_unix_ms":null
    });
    // Inert encoding witness for every bounded pending component together; this
    // is not a physical certificate or a way to settle a live guard.
    projected["progress"]["pending"]["native_edges"] = serde_json::json!({
        "certificate":{"version":1,"manifest":Sha256Digest::from_bytes([6;32]),
            "binding":Sha256Digest::from_bytes([7;32]),"summary":{"version":1,
                "facts":0,"edges":100000,"pages":100000,"metadata_bytes":67108864,"metadata_objects":2000000}},
        "next_page":99999,"logical_certified_unix_ms":u64::MAX,
        "physical_first_unix_ms":u64::MAX,"physical_through_unix_ms":u64::MAX
    });
    projected["progress"]["pending"]["text_ranges"] = serde_json::json!({
        "certificate":{"version":1,"manifest":Sha256Digest::from_bytes([8;32]),
            "binding":{"source":Sha256Digest::from_bytes([9;32]),"payload":Sha256Digest::from_bytes([10;32]),
                "profile":Sha256Digest::from_bytes([11;32])},"pages":65536,"data_bytes":67108864},
        "next_page":65535,"first_unix_ms":u64::MAX,"through_unix_ms":u64::MAX
    });
    integrity::verify::test_write_projection_receipt(&collection, projected.clone())?;
    let projection_path = collection.directory.join("integrity-projection.json");
    let projection_bytes = fs::read(&projection_path)?;
    assert!(projection_bytes.len() <= MAX_METADATA);
    assert_eq!(fs::read(&ordinary_path)?, saved);
    // Source certification and leaf continuation are mutually exclusive. The
    // separate schema-4 source form must also fit with one maximum path and
    // maximum numeric widths, without enlarging ordinary sticky history.
    let mut staged_source = projected.clone();
    staged_source["progress"]
        .as_object_mut()
        .unwrap()
        .remove("pending");
    staged_source["progress"]["source_pending"] = serde_json::json!({
        "inputs":{"version":1,"scope":Sha256Digest::from_bytes([1;32]),
            "keys":[Sha256Digest::from_bytes([2;32]),Sha256Digest::from_bytes([3;32])],
            "values":Sha256Digest::from_bytes([4;32]),"policy":Sha256Digest::from_bytes([5;32]),
            "allowance":1},
        "raw_lines":256*1024*1024,"native_lines":true,"observed_unix_ms":u64::MAX
    });
    integrity::verify::test_write_projection_receipt(&collection, staged_source)?;
    assert!(fs::metadata(&projection_path)?.len() <= MAX_METADATA as u64);
    assert_eq!(fs::read(&ordinary_path)?, saved);
    integrity::verify::test_write_projection_receipt(&collection, projected.clone())?;
    assert_eq!(fs::read(&projection_path)?, projection_bytes);
    projected["progress"]["after"] = serde_json::json!("\n".repeat(8192));
    assert!(integrity::verify::test_write_projection_receipt(&collection, projected).is_err());
    assert_eq!(fs::read(&projection_path)?, projection_bytes);
    assert_eq!(fs::read(&ordinary_path)?, saved);

    let recovery = plain_recovery_epoch(&registry, &lease, identity, job.id, head)?;
    {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        let turn =
            owner.verify_recovery_turn(&mut writer, &recovery, 1, 1 << 20, 200, || Ok(()))?;
        assert!(
            turn.recovery_completed.is_some(),
            "actual empty baseline recovery did not finish"
        );
    }
    assert_eq!(
        fs::read(&ordinary_path)?,
        saved,
        "recovery expanded/rewrote ordinary receipt"
    );
    let recovery_path = collection.directory.join("integrity-recovery.json");
    let actual: serde_json::Value = serde_json::from_slice(&fs::read(&recovery_path)?)?;
    assert!(actual.get("known_damage").is_none());
    let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
    let policy = serde_json::to_value(quota.policy()?)?;
    // Encoding/admission only: these synthetic long cursors are not evidence.
    for path in ["a".repeat(8192), "\u{e9}".repeat(4096)] {
        assert_eq!(path.len(), 8192);
        let mut value = actual.clone();
        value["progress"]["after"] = serde_json::json!(path);
        value["progress"]["objects_complete"] = serde_json::json!(false);
        for field in [
            "started_unix_ms",
            "through_unix_ms",
            "checked_files",
            "checked_bytes",
            "lexical_observed_unix_ms",
        ] {
            value["progress"][field] = serde_json::json!(u64::MAX);
        }
        super::integrity::verify::test_write_recovery_receipt(&collection, value)?;
        eprintln!(
            "owned recovery byte admission: ordinary={}, recovery={}",
            ordinary_bytes.len(),
            fs::metadata(&recovery_path)?.len()
        );
        assert!(fs::metadata(&recovery_path)?.len() <= MAX_METADATA as u64);
        assert_eq!(fs::read(&ordinary_path)?, saved);
    }
    assert_eq!(serde_json::to_value(quota.policy()?)?, policy);
    let before = fs::read(&recovery_path)?;
    let mut escaped = actual.clone();
    escaped["progress"]["after"] = serde_json::json!("\"".repeat(8192));
    assert!(super::integrity::verify::test_write_recovery_receipt(&collection, escaped).is_err());
    assert_eq!(fs::read(&recovery_path)?, before);
    // Actual malformed, foreign, alias and quota refusals preserve both files.
    let mut wrong = actual.clone();
    wrong["namespace"] = serde_json::json!(Incarnation::from_bytes([122; 16]));
    wrong["epoch"]["namespace"] = wrong["namespace"].clone();
    super::integrity::verify::test_write_recovery_receipt(&collection, wrong)?;
    {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        assert!(
            owner
                .verify_recovery_turn(&mut writer, &recovery, 1, 1 << 20, 201, || Ok(()))
                .is_err()
        );
    }
    fs::write(&recovery_path, b"{")?;
    {
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        let mut writer = store.lock()?;
        assert!(
            owner
                .verify_recovery_turn(&mut writer, &recovery, 1, 1 << 20, 202, || Ok(()))
                .is_err()
        );
    }
    super::integrity::verify::test_write_recovery_receipt(&collection, actual.clone())?;
    let link = _temp.path().join("owned-recovery-alias");
    fs::hard_link(&recovery_path, &link)?;
    assert!(!super::integrity::verify::owned_recovery_scratch(
        &recovery_path,
        collection.binding
    ));
    assert!(
        Collection::purge_removed_turn(&registry.get(identity.project)?.registration, &lease)
            .is_err(),
        "owning purge accepted aliased recovery metadata"
    );
    fs::remove_file(&link)?;
    let valid = fs::read(&recovery_path)?;
    let scratch = collection.directory.join(".service-metadata-recovery");
    fs::write(&scratch, &valid)?;
    let foreign_scratch = collection.directory.join(".service-metadata-foreign");
    let mut foreign = actual.clone();
    foreign["owner"] = serde_json::json!(Sha256Digest::from_bytes([123; 32]));
    let foreign = super::integrity::verify::test_recovery_receipt_bytes(foreign)?;
    fs::write(&foreign_scratch, &foreign)?;
    collection.sweep_metadata_scratch()?;
    assert!(!scratch.exists());
    assert_eq!(fs::read(&foreign_scratch)?, foreign);
    fs::remove_file(&foreign_scratch)?;
    let original_policy = quota.policy()?;
    let status = quota.status()?;
    let mut tight = original_policy.clone();
    tight.root_bytes = status.used_bytes + status.reserved_bytes;
    quota.configure(tight)?;
    let refused =
        super::integrity::verify::test_write_recovery_receipt(&collection, actual.clone());
    quota.configure(original_policy)?;
    assert!(refused.is_err());
    assert_eq!(fs::read(&recovery_path)?, valid);
    assert_eq!(fs::read(&ordinary_path)?, saved);
    // Full32 sticky state retains its existing cap and saturation refusal; it is
    // never copied into recovery or silently discarded to admit recovery.
    let mut saturated = serde_json::to_value(&ordinary)?;
    saturated["known_damage"].as_array_mut().unwrap().push(serde_json::json!({
        "incarnation": Incarnation::from_bytes([32;16]), "component": Sha256Digest::from_bytes([32;32]), "observed_unix_ms": u64::MAX
    }));
    let saturated: super::integrity::IntegrityObservation = serde_json::from_value(saturated)?;
    assert!(serde_json::to_vec(&saturated)?.len() <= MAX_METADATA);
    write(&collection, "integrity-observation.json", &saturated)?;
    let saturated_bytes = fs::read(&ordinary_path)?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let refused =
        owner.verify_recovery_turn(&mut store.lock()?, &recovery, 1, 1 << 20, 203, || Ok(()))?;
    assert!(!refused.progress.complete());
    assert!(refused.recovery_completed.is_none());
    assert!(refused.drained.is_some());
    assert_eq!(registry.integrity_audit_veto(&lease)?, Some(job.id));
    assert_eq!(fs::read(&ordinary_path)?, saturated_bytes);
    let refused_receipt: serde_json::Value = serde_json::from_slice(&fs::read(&recovery_path)?)?;
    assert_eq!(refused_receipt["epoch"], actual["epoch"]);
    assert_eq!(refused_receipt["progress"]["unresolved"], true);
    assert_eq!(saturated.known_damage.len(), 32);
    let registration = registry.get(identity.project)?.registration;
    let source_marker = Path::new(&registration.root).join("source-stays.txt");
    fs::write(&source_marker, b"owned recovery purge preserves source")?;
    let unknown = collection.directory.join("unknown-original.txt");
    fs::write(&unknown, b"preserve unknown")?;
    assert!(Collection::purge_removed_turn(&registration, &lease).is_err());
    assert_eq!(fs::read(&unknown)?, b"preserve unknown");
    fs::remove_file(&unknown)?;
    // After complete container ownership proof, known derived filename removal
    // follows the existing contract even if its JSON is foreign/corrupt. Reads
    // and anonymous scratch recognition remain strict; unknown names/links do not.
    fs::write(&recovery_path, b"corrupt derived recovery metadata")?;
    assert!(collection.directory.join("service-owner.json").exists());
    let mut removed = false;
    for _ in 0..8 {
        if Collection::purge_removed_turn(&registration, &lease)? {
            removed = true;
            break;
        }
    }
    assert!(removed, "owned recovery receipt stranded removal");
    assert!(!collection.directory.exists());
    assert_eq!(
        fs::read(&source_marker)?,
        b"owned recovery purge preserves source"
    );
    Ok(())
}

#[test]
fn retained_observation_and_full_verify_settlement_refuse_later_durable_damage() -> Result<()> {
    use airk_core::service::{JobKind, JobOutcome, RequestKey};
    let (_temporary, collection, mut registry, bound, lease, store, scope) = integrity_fixture()?;
    {
        let read = store.current_read(&scope)?;
        collection
            .integrity_owner(&registry, &lease, &bound)?
            .anchor(&read)?;
    }
    let (namespace, epoch) = registry.request_epoch()?;
    let queued = registry.enqueue(
        lease.identity().0,
        namespace,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([185; 16]),
        },
        JobKind::Verify,
    )?;
    let job = registry
        .claim_job_id(&lease, queued.id)?
        .context("Verify not claimed")?
        .id;
    let turn = collection
        .integrity_owner(&registry, &lease, &bound)?
        .verify_turn(&mut store.lock()?, job, 1, 1 << 20, 100, || Ok(()))?;
    let retained = turn
        .retained_completed
        .as_ref()
        .context("retained physical evidence missing")?;
    registry.record_retained_audit(&lease, retained)?;
    let observed = serde_json::to_value(registry.retained_audit_observation(lease.identity().0)?)?;
    // Deliberately persist through the actual control adapter without revoking
    // the old proof's live Arc: only the final SQL reread can reject it.
    registry.persist_integrity_damage(
        &lease,
        scope.incarnation,
        Sha256Digest::from_bytes([91; 32]),
        101,
    )?;
    assert!(registry.record_retained_audit(&lease, retained).is_err());
    assert_eq!(
        serde_json::to_value(registry.retained_audit_observation(lease.identity().0)?)?,
        observed
    );
    let full = turn
        .completed
        .as_ref()
        .context("empty whole-Verify proof missing")?;
    assert!(
        registry
            .complete_job_with_maintenance_and_audit_at(
                &lease,
                job,
                JobOutcome::Succeeded {
                    revision: Some(full.revision()?)
                },
                102,
                None,
                Some(crate::service::registry::AuditEvidence::Complete(full))
            )
            .is_err()
    );
    assert_eq!(registry.integrity_audit_veto(&lease)?, Some(job));
    let (_other_root, _collection, _registry, _bound, foreign, _store, _scope) =
        integrity_fixture()?;
    assert!(registry.record_retained_audit(&foreign, retained).is_err());
    Ok(())
}

#[cfg(windows)]
#[path = "service_private_consumer_tests.rs"]
mod private_consumer_tests;

#[test]
fn recovery_anchor_bootstraps_only_missing_and_preserves_existing_history_or_refusal() -> Result<()>
{
    let ((_temporary, collection, registry, bound, lease, store, scope), job) =
        verify_inputs_fixture(&[("a.txt", "first retained input"), ("b.txt", "later input")])?;
    let owner = collection.integrity_owner(&registry, &lease, &bound)?;
    let first = owner.verify_turn(&mut store.lock()?, job.id, 1, 1 << 20, 100, || Ok(()))?;
    assert_eq!(first.verified_files, 1);
    assert!(!first.work_complete());
    let path = collection.directory.join("integrity-observation.json");
    let mut dated: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    dated["privacy"] =
        serde_json::json!({"owner_census":{"version":1,"objects":123,"observed_unix_ms":55}});
    dated["known_damage"] = serde_json::json!([{"incarnation":Incarnation::from_bytes([194;16]),
        "component":Sha256Digest::from_bytes([194;32]),"observed_unix_ms":60}]);
    let canonical_dated: integrity::IntegrityObservation = serde_json::from_value(dated.clone())?;
    fs::write(&path, serde_json::to_vec(&canonical_dated)?)?;
    let saved = fs::read(&path)?;
    let read = store.current_read(&scope)?;
    owner.anchor_if_missing(&read)?;
    assert_eq!(
        fs::read(&path)?,
        saved,
        "existing anchor's history, ages, privacy or damage was relabeled"
    );
    let mut foreign = dated;
    foreign["namespace"] = serde_json::to_value(Incarnation::from_bytes([195; 16]))?;
    let canonical_foreign: integrity::IntegrityObservation = serde_json::from_value(foreign)?;
    fs::write(&path, serde_json::to_vec(&canonical_foreign)?)?;
    let foreign = fs::read(&path)?;
    assert!(owner.anchor_if_missing(&read).is_err());
    assert_eq!(fs::read(&path)?, foreign);
    fs::write(&path, b"{")?;
    assert!(owner.anchor_if_missing(&read).is_err());
    assert_eq!(fs::read(&path)?, b"{");
    fs::remove_file(&path)?;
    owner.anchor_if_missing(&read)?;
    let bootstrap: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert!(bootstrap.get("verify").is_none());
    assert_eq!(bootstrap["known_damage"], serde_json::json!([]));
    assert_eq!(bootstrap["physical_audit"], "unknown");
    Ok(())
}

#[test]
fn manual_plain_verify_retains_periodic_declared_audit_for_every_cohort_shape() -> Result<()> {
    use crate::service::registry::AuditEvidence;
    use airk_core::service::{JobKind, JobOutcome, JobState, RequestKey};
    // No audit row, an enabled row without a job, promoted automatic work, and
    // explicit manual Verify after Stop all retain the actual physical proof.
    for shape in 0..4u8 {
        let (temporary, collection, mut registry, bound, lease, store, scope) =
            integrity_fixture()?;
        let quota = Quota::open_service(Path::new(&collection.owner.data_root))?;
        {
            let writer = store.lock()?;
            let input = audit_retained_input(
                &store,
                &writer,
                &quota,
                &scope,
                "legacy.txt",
                "actual retained legacy evidence",
            )?;
            publish_audit_input(&store, &writer, &scope, input)?;
        }
        let namespace = registry.incarnation()?;
        if shape > 0 {
            let read = store.current_read(&scope)?;
            registry.observe_retained_audit_index(&lease, &read, 0, 64 << 20)?;
        }
        let automatic = if shape >= 2 {
            let due = registry.due_automatic_audits(0, 8)?;
            assert_eq!(due.len(), 1);
            let job = registry.enqueue_automatic_audit(
                lease.identity().0,
                due[0].1,
                namespace,
                Incarnation::from_bytes([196; 16]),
                0,
            )?;
            if shape == 3 {
                assert_eq!(registry.cancel_pending(job.id)?.state, JobState::Canceled);
                assert!(registry.due_automatic_audits(86_400_100, 8)?.is_empty());
            }
            Some(job)
        } else {
            None
        };
        let (request_namespace, request_epoch) = registry.request_epoch()?;
        let manual = registry.enqueue(
            lease.identity().0,
            namespace,
            &RequestKey {
                namespace: request_namespace,
                epoch: request_epoch,
                nonce: Incarnation::from_bytes([197; 16]),
            },
            JobKind::Verify,
        )?;
        if shape == 2 {
            assert_eq!(manual.id, automatic.as_ref().unwrap().id);
        } else if shape == 3 {
            assert_ne!(manual.id, automatic.as_ref().unwrap().id);
        }
        registry
            .claim_job_id(&lease, manual.id)?
            .context("manual legacy Verify claim")?;
        let context = registry.automatic_audit_context(&lease, manual.id)?;
        if shape == 2 {
            assert!(
                context
                    .as_ref()
                    .context("promoted automatic context missing")?
                    .manual()
            );
        } else {
            assert!(context.is_none());
        }
        let turn = {
            let owner = collection.integrity_owner(&registry, &lease, &bound)?;
            let read = store.current_read(&scope)?;
            owner.anchor(&read)?;
            let mut writer = store.lock()?;
            if let Some(context) = &context {
                owner.verify_automatic_turn(&mut writer, context, 32, 64 << 20, 100, || Ok(()))?
            } else {
                owner.verify_turn(&mut writer, manual.id, 32, 64 << 20, 100, || Ok(()))?
            }
        };
        assert!(turn.work_complete());
        let complete = turn
            .completed
            .as_ref()
            .context("plain Verify completion missing")?;
        assert_eq!(
            complete.revision()?.revision,
            store.current_read(&scope)?.token()?.digest
        );
        assert!(!turn.projection_coverage_complete());
        let query = turn
            .query_completed
            .as_ref()
            .context("plain declared audit proof missing")?;
        assert_eq!(query.observation().scalars.missing_files, 1);
        let outcome = JobOutcome::Succeeded {
            revision: Some(complete.revision()?),
        };
        let expected_outcome = serde_json::to_vec(&outcome)?;
        let record = registry.complete_job_with_query_audit_at(
            &lease,
            manual.id,
            outcome,
            200,
            None,
            (Some(AuditEvidence::Complete(complete)), Some(query)),
        )?;
        assert_eq!(record.state, JobState::Succeeded);
        assert!(registry.integrity_audit_veto(&lease)?.is_none());
        let connection = rusqlite::Connection::open_with_flags(
            temporary
                .path()
                .canonicalize()?
                .join("control/service-1.4.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let saved_outcome: Vec<u8> = connection.query_row(
            "SELECT outcome FROM service_jobs WHERE id=?1",
            [manual.id.to_string()],
            |row| row.get(0),
        )?;
        assert_eq!(
            saved_outcome, expected_outcome,
            "the settled receipt differs from the exact plain Verify outcome"
        );
        let (enabled, next, job): (bool, i64, Option<String>) = connection.query_row(
            "SELECT intent IS NOT NULL,next_ms,job FROM service_background_audit WHERE project=?1",
            [lease.identity().0.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert!(enabled);
        assert_eq!(
            next, 86_400_100,
            "physical due date did not preserve original observation"
        );
        assert!(job.is_none());
        assert!(registry.due_automatic_audits(86_400_099, 8)?.is_empty());
        assert_eq!(registry.due_automatic_audits(86_400_100, 8)?.len(), 1);
        assert_eq!(
            registry
                .retained_audit_observation(lease.identity().0)?
                .context("retained physical dates absent")?
                .source_first_unix_ms,
            100
        );
    }
    Ok(())
}

#[test]
fn permanent_policy_survives_owned_purge_and_corruption_never_authorizes_deletion() -> Result<()> {
    use crate::current::policy_capsule::PolicyCapsule;
    use airk_core::{
        index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
        source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
    };
    let (_temporary, collection, registry, _bound, lease, _store, _scope) = integrity_fixture()?;
    let registration = registry.get(lease.identity().0)?.registration;
    let source = Path::new(&registration.root).join("policy-source-stays.txt");
    fs::write(&source, b"original policy source")?;
    let root_id = SourceRootId::from_identity(Incarnation::from_bytes([69; 16]));
    let mut capsule = PolicyCapsule {
        schema: 1,
        operation_id: Incarnation::from_bytes([70; 16]),
        application: None,
        planned_removal: None,
        policy: SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(Incarnation::from_bytes([71; 16])),
            owner_binding: registration.binding,
            namespace: "collections-1.4".into(),
            collection: registration.collection.clone(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id: root_id,
                canonical_path: registration.root.clone(),
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: vec![DenyRule {
                source_root_id: root_id,
                kind: PathScope::Exact,
                path: "policy-source-stays.txt".into(),
                rule_id: DenyId::from_identity(Incarnation::from_bytes([72; 16])),
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            }],
            generated_files: None,
        },
    };
    let owner_path = collection.directory.join("service-owner.json");
    let original_binding = collection.binding;
    collection.retain_source_policy(&capsule.policy)?;
    assert_eq!(
        owner_digest(&json::<Owner>(&owner_path)?)?,
        original_binding,
        "policy marker changed immutable ownership"
    );
    let marker_bytes = fs::read(&owner_path)?;
    let mut conflicting = capsule.policy.clone();
    conflicting.denies[0].path = "different-file.txt".into();
    assert!(collection.retain_source_policy(&conflicting).is_err());
    assert_eq!(fs::read(&owner_path)?, marker_bytes);
    let previous = capsule.policy.clone();
    capsule.policy.epoch = capsule.policy.epoch.next()?;
    collection.retain_source_policy(&capsule.policy)?;
    assert!(collection.retain_source_policy(&previous).is_err());
    let fresh = Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?;
    assert_eq!(fresh.binding, original_binding);
    assert_eq!(
        fresh.required_source_policy(),
        Some(airk_core::index_catalog::PolicyReference {
            epoch: capsule.policy.epoch,
            digest: capsule.policy.identity()?
        })
    );
    capsule.save(&collection.directory)?;
    let path = collection.directory.join("source-policy.json");
    let valid = fs::read(&path)?;
    let active = fs::read(collection.directory.join("active.json"))?;
    fs::write(&path, b"corrupt permanent enforcement copy")?;
    assert!(Collection::purge_removed_turn(&registration, &lease).is_err());
    assert_eq!(fs::read(collection.directory.join("active.json"))?, active);
    let mut foreign = capsule.clone();
    foreign.policy.owner_binding = Sha256Digest::from_bytes([73; 32]);
    fs::write(&path, serde_json::to_vec(&foreign)?)?;
    assert!(Collection::purge_removed_turn(&registration, &lease).is_err());
    assert_eq!(fs::read(collection.directory.join("active.json"))?, active);
    fs::write(&path, &valid)?;
    let mut complete = false;
    for _ in 0..8 {
        if Collection::purge_removed_turn(&registration, &lease)? {
            complete = true;
            break;
        }
    }
    assert!(
        complete,
        "permanent enforcement copy stranded owned cleanup"
    );
    assert_eq!(fs::read(&path)?, valid);
    assert!(!collection.directory.join("incarnations").exists());
    assert!(collection.directory.join("service-owner.json").is_file());
    assert!(Collection::purge_removed_turn(&registration, &lease)?);
    // A preserved capsule alone is still enforcement state, never a new empty collection.
    fs::remove_file(collection.directory.join("service-owner.json"))?;
    assert!(Collection::purge_removed_turn(&registration, &lease)?);
    assert!(
        Collection::initialize(
            Path::new(&registration.data_root),
            &registration.root,
            &registration.collection,
            Incarnation::from_bytes([74; 16])
        )
        .is_err()
    );
    assert_eq!(fs::read(&path)?, valid);
    assert_eq!(fs::read(&source)?, b"original policy source");
    Ok(())
}

/// Model the actual predecessor's current owner parser, not a fake artifact/profile.
/// Its cached FileStore still rereads this header after acquiring a shared Gate.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct PreRetentionCurrentOwner {
    version: u32,
    scope: CurrentScope,
    capacity: u64,
    #[serde(default)]
    query_projection_version: Option<u32>,
}

#[test]
fn retention_barrier_excludes_actual_readers_and_preserves_publication_and_source() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let base = temporary.path().canonicalize()?;
    let data = base.join("data");
    let source = base.join("source");
    fs::create_dir(&data)?;
    fs::create_dir(&source)?;
    fs::write(source.join("original.rs"), b"fn original() {}")?;
    let root = source.to_str().context("non-UTF-8 fixture source")?;
    let slot = Incarnation::from_bytes([62; 16]);
    let collection = Collection::initialize(&data, root, "fixture", slot)?;
    let store = collection.selected_store()?;
    let token = initialize(&store, root, slot)?;
    let scope = store
        .current_scope(root, "fixture")?
        .context("missing current")?;
    let quota = Quota::open_service(&data)?;
    let prior_owner = fs::read(collection.directory.join("service-owner.json"))?;
    let prior_current = fs::read(store.directory().join("current-owner.json"))?;
    serde_json::from_slice::<PreRetentionCurrentOwner>(&prior_current)?;
    let read = store.current_read(&scope)?;
    let writer = store.lock()?;
    let error = collection
        .require_extraction_contract(&store, &writer, &quota, 3)
        .expect_err("active actual current reader must defer capability activation");
    assert!(
        error
            .downcast_ref::<crate::current::CurrentGateContention>()
            .is_some()
    );
    assert_eq!(
        fs::read(collection.directory.join("service-owner.json"))?,
        prior_owner
    );
    assert_eq!(
        fs::read(store.directory().join("current-owner.json"))?,
        prior_current
    );
    drop(read);
    collection.require_extraction_contract(&store, &writer, &quota, 3)?;
    collection.require_extraction_contract(&store, &writer, &quota, 3)?;
    assert!(
        collection
            .require_extraction_contract(&store, &writer, &quota, 4)
            .is_err()
    );
    drop(writer);
    let current = fs::read(store.directory().join("current-owner.json"))?;
    assert!(serde_json::from_slice::<PreRetentionCurrentOwner>(&current).is_err());
    let stable: serde_json::Value =
        serde_json::from_slice(&fs::read(collection.directory.join("service-owner.json"))?)?;
    assert_eq!(stable["required_extraction_contract"], 3);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&current)?["required_extraction_contract"],
        3
    );
    let reopened = Collection::existing(&data, root, "fixture")?;
    assert_eq!(reopened.binding, collection.binding);
    assert_eq!(store.current_read(&scope)?.token()?, token);
    assert_eq!(fs::read(source.join("original.rs"))?, b"fn original() {}");
    // A new replacement slot created through an already cached Collection must
    // inherit the current stable barrier rather than the cached owner clone.
    let next_slot = Incarnation::from_bytes([63; 16]);
    let next = FileStore::new(collection.slot(next_slot));
    initialize(&next, root, next_slot)?;
    let next_owner: serde_json::Value =
        serde_json::from_slice(&fs::read(next.directory().join("current-owner.json"))?)?;
    assert_eq!(next_owner["required_extraction_contract"], 3);
    let writer = next.lock()?;
    assert!(
        collection
            .require_extraction_contract(&next, &writer, &quota, 3)
            .is_err()
    );
    Ok(())
}

#[test]
fn selected_plain_collection_retains_both_extraction_contract_markers() -> Result<()> {
    let (_temp, collection, _registry, _bound, _lease, store, scope) = integrity_fixture()?;
    let source = std::path::Path::new(&scope.root).join("kept.txt");
    fs::write(&source, b"unchanged source")?;
    let token = store.current_read(&scope)?.token()?;
    let quota = Quota::open_service(&collection.owner.data_root)?;
    let writer = store.lock()?;
    collection.require_extraction_contract(&store, &writer, &quota, 3)?;
    let stable = collection.directory.join("service-owner.json");
    let lower = store.directory().join("current-owner.json");
    for marker in [&stable, &lower] {
        let value: serde_json::Value = serde_json::from_slice(&fs::read(marker)?)?;
        assert_eq!(value["required_extraction_contract"], 3);
    }
    let exact = fs::read(&lower)?;
    fs::write(
        &lower,
        String::from_utf8(exact.clone())?.replace(",\"required_extraction_contract\":3", ""),
    )?;
    assert_ne!(fs::read(&lower)?, exact);
    collection.require_extraction_contract(&store, &writer, &quota, 3)?;
    assert_eq!(fs::read(lower)?, exact);
    assert_eq!(store.current_read(&scope)?.token()?, token);
    let input = audit_retained_input(
        &store,
        &writer,
        &quota,
        &scope,
        "kept.txt",
        "unchanged source",
    )?;
    let next = publish_audit_input(&store, &writer, &scope, input)?.token;
    assert_ne!(next, token);
    assert_eq!(store.current_read(&scope)?.token()?, next);
    assert_eq!(fs::read(source)?, b"unchanged source");
    Ok(())
}

/// A slot that another directory replaces is not deleted under its old path,
/// whether that happens before the last check or after it.
#[test]
fn a_replaced_slot_survives_the_removal_and_leaves_it_pending() -> Result<()> {
    for step in ["slot inventory", "slot admitted"] {
        let (_temporary, collection, registry, _bound, lease, store, _scope) = integrity_fixture()?;
        let registration = registry.get(lease.identity().0)?.registration;
        let slot = store.directory().canonicalize()?;
        drop(store);
        let stored = fs::read_dir(&slot)?.count();
        assert!(slot.join("index.sqlite3").is_file() && stored > 1);
        let away = slot
            .parent()
            .context("incarnations")?
            .join("..")
            .join("away");
        let target = away.clone();
        super::REMOVAL_STEPS.set(Some(Box::new(move |reached, path| {
            if reached == step {
                fs::rename(path, &target)?;
                fs::create_dir(path)?;
                fs::write(path.join("index.sqlite3"), b"not ours")?;
            }
            Ok(())
        })));
        let turn = Collection::purge_removed_turn(&registration, &lease);
        super::REMOVAL_STEPS.set(None);
        let error = turn
            .err()
            .with_context(|| format!("{step}: a replaced slot"))?;
        assert_eq!(
            fs::read(slot.join("index.sqlite3"))?,
            b"not ours",
            "{step}: {error:#}"
        );
        assert_eq!(fs::read_dir(&slot)?.count(), 1);
        // Only a slot that was checked loses its files, wherever its path is.
        let left: Vec<_> = fs::read_dir(&away)?
            .map(|entry| Ok(entry?.file_name()))
            .collect::<Result<_>>()?;
        if step == "slot inventory" {
            assert!(left.len() >= stored, "{left:?}");
        } else {
            // The turn stops before the owner record, which goes last.
            assert_eq!(left, ["current-owner.json"]);
        }
        assert!(collection.directory.join("service-owner.json").is_file());
    }
    Ok(())
}

/// The same holds for one file in a slot that stays where it is.
#[test]
fn a_replaced_file_in_a_held_slot_survives_the_removal_and_leaves_it_pending() -> Result<()> {
    let (_temporary, collection, registry, _bound, lease, store, _scope) = integrity_fixture()?;
    let registration = registry.get(lease.identity().0)?.registration;
    let slot = store.directory().canonicalize()?;
    drop(store);
    let away = collection.directory.with_extension("away");
    let target = away.clone();
    super::REMOVAL_STEPS.set(Some(Box::new(move |reached, path| {
        if reached == "slot admitted" {
            fs::rename(path.join("index.sqlite3"), &target)?;
            fs::write(path.join("index.sqlite3"), b"not ours")?;
        }
        Ok(())
    })));
    let turn = Collection::purge_removed_turn(&registration, &lease);
    super::REMOVAL_STEPS.set(None);
    let error = turn.err().context("a replaced file was deleted")?;
    assert!(
        format!("{error:#}").contains("removal file changed"),
        "{error:#}"
    );
    assert_eq!(fs::read(slot.join("index.sqlite3"))?, b"not ours");
    assert!(away.is_file() && collection.directory.join("service-owner.json").is_file());
    // With its own file back, the removal goes on.
    fs::rename(&away, slot.join("index.sqlite3"))?;
    while !Collection::purge_removed_turn(&registration, &lease)? {}
    assert!(!collection.directory.try_exists()?);
    Ok(())
}

/// The mark of a damaged index keeps the cause below it, so the failure code
/// still names what was found.
#[test]
fn a_damaged_index_keeps_the_code_of_its_cause() -> Result<()> {
    use crate::{
        diagnostics::failure_code,
        index::{DATABASE_FILE, is_corrupt_index_error},
    };
    type Damage = fn(&Collection, &Path) -> Result<()>;
    let cases: [(&str, Damage); 8] = [
        ("metadata_incomplete", |collection, _| {
            Ok(fs::write(collection.directory.join("active.json"), b"")?)
        }),
        ("metadata_incomplete", |collection, _| {
            let manifest = collection.directory.join("active.json");
            Ok(fs::write(manifest, b"{\"version\":140")?)
        }),
        ("metadata_json_invalid", |collection, _| {
            let manifest = collection.directory.join("active.json");
            Ok(fs::write(manifest, b"not json")?)
        }),
        // Windows and Unix both number a missing file 2.
        ("filesystem_error_2", |_, slot| {
            Ok(fs::remove_dir_all(slot)?)
        }),
        ("sqlite_error_26", |_, slot| {
            Ok(fs::write(slot.join(DATABASE_FILE), [7; 4096])?)
        }),
        ("metadata_incomplete", |_, slot| {
            set_meta(slot, "scope", b"")
        }),
        ("metadata_incomplete", |_, slot| {
            set_meta(slot, "collection_state", b"{")
        }),
        ("metadata_json_invalid", |_, slot| {
            set_meta(slot, "scope", b"{]")
        }),
    ];
    fn set_meta(slot: &Path, key: &str, value: &[u8]) -> Result<()> {
        let database = rusqlite::Connection::open(slot.join(DATABASE_FILE))?;
        let sql = "UPDATE meta SET value=?1 WHERE key=?2";
        ensure!(database.execute(sql, rusqlite::params![value, key])? == 1);
        Ok(())
    }
    for (number, (code, damage)) in cases.into_iter().enumerate() {
        let data = tempfile::tempdir()?;
        let slot = Incarnation::from_bytes([1; 16]);
        let collection = Collection::initialize(data.path(), "/root", "fixture", slot)?;
        let store = collection.selected_store()?;
        initialize(&store, "/root", slot)?;
        let read = || -> Result<()> {
            collection.manifest()?;
            let scope = store.current_scope("/root", "fixture")?.context("scope")?;
            store.current_read(&scope)?.token()?;
            Ok(())
        };
        read()?;
        damage(&collection, store.directory())?;
        let error = read().unwrap_err();
        assert!(is_corrupt_index_error(&error), "{number}: {error:#}");
        assert_eq!(
            failure_code(&error).as_deref(),
            Some(code),
            "{number}: {error:#}"
        );
    }
    Ok(())
}

#[test]
fn a_proved_rebuild_retires_unlisted_owned_copies_in_bounded_turns() -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let data = fixture.path().join("data");
    let source = fixture.path().join("source");
    fs::create_dir(&data)?;
    fs::create_dir(&source)?;
    let source = source.canonicalize()?;
    let root = source.to_str().context("fixture root")?;
    let collection =
        Collection::initialize(&data, root, "fixture", Incarnation::from_bytes([1; 16]))?;
    let old = collection.select()?;
    initialize(&old.store, root, Incarnation::from_bytes([1; 16]))?;
    let settings = settings_digest(&old.store, root)?;
    let previous = collection.manifest()?.active;
    let owned = (2..=10)
        .map(|id| Incarnation::from_bytes([id; 16]))
        .collect::<Vec<_>>();
    for &slot in &owned {
        let store = collection.context_store(collection.slot(slot))?;
        fs::create_dir(store.directory())?;
        initialize(&store, root, slot)?;
    }
    let unknown = Incarnation::from_bytes([31; 16]);
    fs::create_dir(collection.slot(unknown))?;
    fs::write(
        collection.slot(unknown).join("unknown.txt"),
        b"not an owned publication",
    )?;

    fs::write(collection.directory.join("active.json"), b"{\"version\":")?;
    assert!(
        collection
            .begin_replacement(
                Incarnation::from_bytes([14; 16]),
                Sha256Digest::from_bytes([16; 32])
            )
            .is_err()
    );
    let empty = Incarnation::from_bytes([11; 16]);
    assert!(collection.repair_damaged_selection(empty, previous, settings, None, || Ok(None))?);
    assert_eq!(collection.retire()?.removed_directories, 0);
    assert!(owned.iter().all(|slot| collection.slot(*slot).is_dir()));
    assert!(collection.slot(previous).is_dir());

    let fresh = Incarnation::from_bytes([12; 16]);
    let mut replacement =
        collection.begin_replacement(fresh, Sha256Digest::from_bytes([16; 32]))?;
    initialize(&replacement.store(), root, fresh)?;
    replacement.commit(None, settings)?;
    drop(replacement);
    assert!(collection.retire()?.pending > 0);
    assert!(
        collection.slot(previous).is_dir(),
        "the old reader still holds its copy"
    );
    drop(old);
    for _ in 0..=owned.len() + 2 {
        collection.retire()?;
        assert!(collection.manifest()?.retired.len() <= MAX_RETIRED);
    }
    assert!(owned.iter().all(|slot| !collection.slot(*slot).exists()));
    assert!(!collection.slot(previous).exists());
    assert!(!collection.slot(empty).exists());
    assert_eq!(collection.manifest()?.active, fresh);
    assert_eq!(
        fs::read(collection.slot(unknown).join("unknown.txt"))?,
        b"not an owned publication"
    );
    Ok(())
}

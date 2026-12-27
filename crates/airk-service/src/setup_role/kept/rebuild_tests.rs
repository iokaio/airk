// SPDX-License-Identifier: Apache-2.0
//! The kept-data Setup completion step and the real worker that takes its job.
use super::*;
use crate::setup_role::{Mode, Setup, plan, transaction::tests::fixture};
use airk_core::{
    SearchQuery,
    catalog_setup::SetupSource,
    identity::Sha256Digest,
    install_record::{OperationKind, SetupReceipt},
    service::{JobKind, JobRecord, JobState, ProjectRegistration, RequestKey},
};
use airk_kernel::{
    Kernel,
    service_broker::{Broker, BrokerLimits, new_instance_id},
};
use airk_store::service::{ServiceLease, registry::ServiceRegistry};
use std::{
    collections::BTreeMap,
    fs,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};

pub(in crate::setup_role) fn register(
    registry: &mut ServiceRegistry,
    control: &Path,
    root: &Path,
    data: &Path,
    name: &str,
    seed: u8,
) -> Result<ProjectRegistration> {
    fs::create_dir(root)?;
    fs::write(root.join("note.txt"), "quartz lighthouse\n")?;
    let registration = airk_kernel::service_projects::registration(root, data, name)?;
    airk_host::catalog_test_fixture::reviewed_folder(
        registry,
        &registration,
        vec![SetupSource {
            canonical_path: registration.root.clone(),
            aliases: vec![],
            owner: true,
        }],
        seed,
    )?;
    airk_store::service::data_scope::bind(data, control, registry.incarnation()?)?;
    drop(Kernel::open_service_collection(
        root,
        Some(data.into()),
        name,
    )?);
    Ok(registration)
}

pub(in crate::setup_role) fn start(
    control: &Path,
    registry: &mut ServiceRegistry,
) -> Result<airk_supervisor::project_supervisor::Supervisor> {
    let control = control.canonicalize()?;
    let service = new_instance_id()?;
    let lease = Arc::new(ServiceLease::acquire(&control)?);
    registry.record_service_instance(&lease, service)?;
    let (log, _log_guard) = airk_host::service_logs::Log::start(control.clone(), service);
    airk_supervisor::project_supervisor::Supervisor::start(
        control,
        service,
        Arc::new(Mutex::new(Broker::new(service, BrokerLimits::service())?)),
        Arc::new(AtomicBool::new(true)),
        Default::default(),
        log,
        lease,
        airk_supervisor::runtime_metadata::project_worker_hooks(),
    )
}

pub(in crate::setup_role) async fn succeeded(
    registry: &ServiceRegistry,
    job: JobRecord,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let record = registry.job(job.id)?;
        if !matches!(record.state, JobState::Pending | JobState::Running) {
            ensure!(
                record.state == JobState::Succeeded,
                "worker failed: {record:?}"
            );
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "Setup rebuild worker did not settle: {record:?}"
        );
        tokio::task::yield_now().await;
    }
}

pub(in crate::setup_role) fn collection(registration: &ProjectRegistration) -> PathBuf {
    Path::new(&registration.data_root)
        .join("collections-1.4")
        .join(&registration.collection)
}

pub(in crate::setup_role) fn snapshot(root: &Path) -> Result<BTreeMap<PathBuf, Sha256Digest>> {
    fn read(root: &Path, base: &Path, files: &mut BTreeMap<PathBuf, Sha256Digest>) -> Result<()> {
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                read(&entry.path(), base, files)?;
            } else {
                files.insert(
                    entry.path().strip_prefix(base)?.into(),
                    files::digest_bytes(&fs::read(entry.path())?),
                );
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    read(root, root, &mut files)?;
    Ok(files)
}

pub(in crate::setup_role) fn damage_index(
    registration: &ProjectRegistration,
    selected: airk_core::identity::Incarnation,
    damage: &str,
) -> Result<()> {
    let directory = collection(registration);
    let active = directory.join("active.json");
    match damage {
        "truncated" => fs::write(active, b"{\"version\":140,")?,
        "empty" => fs::write(active, b"")?,
        "missing manifest" => fs::remove_file(active)?,
        "missing slot" => {
            fs::remove_dir_all(directory.join("incarnations").join(selected.to_string()))?
        }
        _ => unreachable!(),
    }
    Ok(())
}

pub(in crate::setup_role) fn check_rebuilt(
    registry: &ServiceRegistry,
    project: &ProjectRegistration,
    before: &airk_core::service_inspection::InspectionObservation,
) -> Result<()> {
    let current = registry
        .inspection(project.binding)?
        .context("inspection missing after Rebuild")?;
    assert_eq!(
        current.snapshot.settings_digest,
        before.snapshot.settings_digest
    );
    assert_ne!(current.snapshot.incarnation, before.snapshot.incarnation);
    let kernel = Kernel::open_service_collection(
        Path::new(&project.root),
        Some(PathBuf::from(&project.data_root)),
        &project.collection,
    )?;
    let hits = kernel
        .refresh_service_snapshot()?
        .search(&SearchQuery {
            text: "quartz".into(),
            path_prefix: None,
            limit: 10,
            max_bytes: 4096,
        })?
        .hits;
    assert_eq!(
        hits.first()
            .context("rebuilt index is not searchable")?
            .citation
            .path,
        "note.txt"
    );
    Ok(())
}

fn kept_setup(
    base: &Path,
    mut operation: airk_core::install_record::SetupOperation,
) -> Result<Setup> {
    operation.kind = OperationKind::Install;
    operation.requested_by = match plan::Host::current() {
        plan::Host::Windows => "inno",
        plan::Host::Macos => "dmg",
        _ => "install-sh",
    }
    .into();
    operation.operation_id = new_instance_id()?;
    let data = Sha256Digest::from_bytes([2; 32]);
    let payload = serde_json::to_vec(&serde_json::json!({
        "schema":"airk-service-payload/1","version":env!("CARGO_PKG_VERSION"),
        "channel":"stable","target":"x86_64-unknown-linux-gnu",
        "executables":{"airk":"service/airksvc","airkctl":"bin/airk"},
        "files":{"service/airksvc":{"sha256":data,"bytes":3},"bin/airk":{"sha256":data,"bytes":3}},
        "admin_assets":{"bundle_sha256":data,"inventory_sha256":data},
        "signing":{"platform":"linux","signed":false,"integrity":"record-sha256"}
    }))?;
    operation.payload_inventory_sha256 = files::digest_bytes(&payload);
    let receipt = SetupReceipt {
        schema: airk_core::install_record::SETUP_RECEIPT_SCHEMA.into(),
        operation_id: operation.operation_id,
        operation_sha256: files::digest_bytes(&serde_json::to_vec(&operation)?),
        kind: operation.kind,
        expires_unix_ms: operation.expires_unix_ms,
        steps: Vec::new(),
        leftovers: Vec::new(),
        retired: Vec::new(),
        failure: None,
        closed: false,
    };
    Ok(Setup {
        inventory: files::PayloadInventory::decode(&payload, operation.payload_inventory_sha256)?,
        operation_path: base.join("operation.json"),
        mode: Mode::Complete,
        receipt,
        operation,
        existing: None,
        clock: super::super::system_clock,
        host: plan::Host::current(),
        readiness: None,
        owner: None,
        purge_control: None,
        purged_data_root: None,
        takeover: None,
    })
}

#[tokio::test]
async fn kept_selection_is_rebuilt_through_setup_and_the_real_worker_twice() -> Result<()> {
    let owned = fixture(false)?;
    let base = owned
        .pointer
        .parent()
        .context("fixture parent")?
        .join("kept-data");
    let source = base.with_file_name("documents");
    let sibling_source = base.with_file_name("healthy-documents");
    let prior = owned.original.record.install_id;
    let local = |index| {
        base.join(plan::managed_storage_suffix(prior, index))
            .to_string_lossy()
            .into_owned()
    };
    let mut operation = owned.operation.clone();
    operation.locations = Locations {
        program: owned.original.record.locations.program.clone(),
        data: local(0),
        state: local(1),
        cache: local(2),
        logs: local(3),
    };
    for path in operation.locations.retained_paths() {
        airk_ipc::endpoint::prepare_root(Path::new(path))?;
    }
    let control = Path::new(&operation.locations.state);
    let data = Path::new(&operation.locations.data);
    let mut registry = airk_host::catalog_test_fixture::authority_one(control, new_instance_id()?)?;
    let project = register(&mut registry, control, &source, data, "notes", 11)?;
    let healthy = register(&mut registry, control, &sibling_source, data, "healthy", 51)?;
    // Isolate Setup from the independently scheduled integrity audit that
    // can queue a job as soon as the sibling's first publication appears.
    registry.suspend_automatic_audit(
        healthy.binding,
        crate::setup_role::system_clock(),
        180_000,
    )?;
    let worker = start(control, &mut registry)?;
    for folder in [&project, &healthy] {
        let (namespace, epoch) = registry.request_epoch()?;
        let job = registry.enqueue(
            folder.binding,
            new_instance_id()?,
            &RequestKey {
                namespace,
                epoch,
                nonce: new_instance_id()?,
            },
            JobKind::Index,
        )?;
        succeeded(&registry, job).await?;
    }
    drop(worker);
    registry.pause(healthy.binding, true)?;
    let sibling_jobs = |registry: &ServiceRegistry| -> Result<Vec<_>> {
        Ok(registry
            .queued_jobs_observation(healthy.binding, 32)?
            .into_iter()
            .map(|job| (job.id, job.kind, job.state))
            .collect())
    };
    let healthy_path = collection(&healthy);
    let healthy_bytes = snapshot(&healthy_path)?;

    for damage in ["truncated", "empty", "missing manifest", "missing slot"] {
        for _ in 0..2 {
            let seen = registry
                .inspection(project.binding)?
                .context("inspection missing before Setup")?;
            damage_index(&project, seen.snapshot.incarnation, damage)?;
            let classified = super::super::in_place::kept_publications(control, Some(data), true)?;
            assert!(
                classified
                    .unreadable
                    .iter()
                    .map(|index| index.binding)
                    .chain(classified.unavailable.iter().map(|index| index.binding))
                    .any(|binding| binding == project.binding),
                "{damage}"
            );
            let mut setup = kept_setup(&base, operation.clone())?;
            assert!(reuses_storage(&setup.operation, setup.install_id()));
            // A previously scheduled Verify can already be pending on a
            // paused sibling. The Setup receipt may neither add nor change a job.
            let healthy_jobs_before = sibling_jobs(&registry)?;
            assert!(
                healthy_jobs_before
                    .iter()
                    .all(|(_, kind, _)| *kind == JobKind::Verify)
            );
            index_again(&mut setup)?;
            let pending = registry
                .next_pending_job(project.binding)?
                .context("Setup queued no rebuild")?;
            assert_eq!(pending.kind, JobKind::Rebuild, "{damage}");
            assert_eq!(sibling_jobs(&registry)?, healthy_jobs_before);
            index_again(&mut setup)?;
            assert_eq!(sibling_jobs(&registry)?, healthy_jobs_before);
            assert_eq!(
                registry.next_pending_job(project.binding)?.unwrap().id,
                pending.id
            );
            assert_eq!(snapshot(&healthy_path)?, healthy_bytes);
            let worker = start(control, &mut registry)?;
            succeeded(&registry, pending).await?;
            drop(worker);
            check_rebuilt(&registry, &project, &seen)
                .with_context(|| format!("after Setup rebuilt {damage}"))?;
            assert_eq!(snapshot(&healthy_path)?, healthy_bytes);
        }
    }
    Ok(())
}

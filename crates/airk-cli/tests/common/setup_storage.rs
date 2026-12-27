// SPDX-License-Identifier: Apache-2.0
//! Setup inspection after real source workers fail their first passes.
use super::*;
use airk_core::service::{
    ControlMethod as Method, JobKind, JobOutcome, ProjectRegistration, RequestKey,
};
use airk_store::service::{
    collection::Collection,
    registry::{ServiceRegistry, checkpoint::inspect_recoverable_publications},
};

fn resources(owner: &Path, name: &str) -> Result<(std::path::PathBuf, ProjectRegistration)> {
    let root = common::runtime_control(owner, "runtime")?;
    let source = owner.join("source");
    let data = owner.join("data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    use airk_core::catalog_setup::SetupSource;

    let nonce = airk_kernel::service_broker::new_instance_id;
    let mut registry = airk_host::catalog_test_fixture::authority_one(&root, nonce()?)?;
    airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
    let project = airk_kernel::service_projects::registration(&source, &data, name)?;
    let collection = Collection::initialize(&data, &project.root, name, nonce()?)?;
    let mut sources = vec![SetupSource {
        canonical_path: project.root.clone(),
        aliases: vec![],
        owner: true,
    }];
    if name == "new-folder" {
        let extra = owner.join("secondary");
        fs::create_dir(&extra)?;
        let store = collection.select_for_diagnostics()?;
        let _writer = store.lock()?;
        let mut config = airk_store::roots::RootConfig::load(store.directory(), &project.root)?;
        config.add(
            "second",
            &extra,
            Path::new(&project.root),
            Path::new(&project.data_root),
        )?;
        config.save(store.directory())?;
        sources.push(SetupSource {
            canonical_path: config.roots["second"].clone(),
            aliases: vec!["second".into()],
            owner: false,
        });
    }
    airk_host::catalog_test_fixture::reviewed_folder(&mut registry, &project, sources, 0x53)?;
    Ok((root, project))
}

fn first_pass(root: &Path, project: &ProjectRegistration) -> Result<String> {
    let mut registry =
        ServiceRegistry::open(root, airk_kernel::service_broker::new_instance_id()?)?;
    let (namespace, epoch) = registry.request_epoch()?;
    let nonce = airk_kernel::service_broker::new_instance_id;
    let job = registry.enqueue(
        project.binding,
        nonce()?,
        &RequestKey {
            namespace,
            epoch,
            nonce: nonce()?,
        },
        JobKind::Index,
    )?;
    drop(registry);
    let mut children = Children(vec![start(root)?]);
    wait_ready(root)?;
    let until = Instant::now() + Duration::from_secs(45);
    let code = loop {
        let receipt = ServiceRegistry::open_saved(root)?.job(job.id)?;
        match receipt.outcome {
            Some(JobOutcome::Failed { code }) => break code,
            Some(other) => anyhow::bail!("first scan did not fail: {other:?}"),
            None => {
                ensure!(
                    Instant::now() < until,
                    "no failed first scan receipt: {receipt:?}"
                );
                std::thread::sleep(Duration::from_millis(30));
            }
        }
    };
    common::block_on(async {
        common::registry::request(root, Method::Shutdown).await?;
        Ok(())
    })?;
    ensure!(
        wait_exit(&mut children.0[0])?,
        "worker did not stop after its failed scan"
    );
    Ok(code)
}

#[test]
fn g15_real_first_worker_cannot_list_source_after_opening_collection() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let (root, project) = resources(owner.path(), "new-folder")?;
    fs::write(Path::new(&project.root).join("document.txt"), "document")?;
    let extra = owner.path().join("secondary");
    fs::rename(&extra, extra.with_extension("offline"))?;
    let storage = Path::new(&project.data_root)
        .join("collections-1.4")
        .join("new-folder");
    assert!(
        !storage.join(".current-gates").exists(),
        "the worker must open the gates"
    );
    assert_eq!(first_pass(&root, &project)?, "source_unavailable");
    assert!(storage.join(".current-gates").is_dir());
    let found = inspect_recoverable_publications(&root)?;
    assert_eq!(found.never_indexed, ["new-folder"]);
    assert!(
        found.unavailable.is_empty() && found.unreadable.is_empty(),
        "{found:?}"
    );
    Ok(())
}

#[test]
fn g15_real_partial_first_worker_publication_remains_missing_when_lost() -> Result<()> {
    for lost_collection in [false, true] {
        let owner = tempfile::tempdir()?;
        let (root, project) = resources(owner.path(), "partial-folder")?;
        let source = Path::new(&project.root);
        let data = Path::new(&project.data_root);
        for id in 0..40 {
            fs::write(
                source.join(format!("{id:02}.txt")),
                "The partialneedle appeared in the first batch.",
            )?;
        }
        let kernel = airk_kernel::Kernel::open_service_collection(
            source,
            Some(data.to_path_buf()),
            "partial-folder",
        )?;
        kernel.configure_scan_limits(airk_kernel::limits::ScanLimits {
            files: 35,
            ..Default::default()
        })?;
        drop(kernel);
        let code = first_pass(&root, &project)?;
        assert!(code.contains("source_file_limit_exceeded"), "{code}");
        let collection = Collection::existing(data, &project.root, "partial-folder")?;
        let current = collection.select_for_diagnostics()?;
        let database = current.directory().join(airk_store::index::DATABASE_FILE);
        assert!(database.with_file_name("current-owner.json").is_file());
        let kernel = airk_kernel::Kernel::open_service_collection_for_diagnostics(
            source,
            Some(data.to_path_buf()),
            "partial-folder",
        )?;
        let found = kernel.search(&airk_core::SearchQuery {
            text: "partialneedle".into(),
            path_prefix: None,
            limit: 5,
            max_bytes: 65_536,
        })?;
        assert!(
            !found.hits.is_empty(),
            "the worker never published its first batch"
        );
        drop(kernel);

        if lost_collection {
            let collection_path = data.join("collections-1.4/partial-folder");
            fs::rename(&collection_path, collection_path.with_extension("offline"))?;
        } else {
            fs::rename(&database, database.with_extension("offline"))?;
        }
        let lost = inspect_recoverable_publications(&root)?;
        assert!(
            lost.never_indexed.is_empty() && lost.unreadable.is_empty(),
            "{lost:?}"
        );
        assert_eq!(lost.unavailable.len(), 1, "{lost:?}");
        assert_eq!(lost.unavailable[0].binding, project.binding);
    }
    Ok(())
}

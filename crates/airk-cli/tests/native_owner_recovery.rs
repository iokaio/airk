// SPDX-License-Identifier: Apache-2.0
//! Native-owner admission and strict reads of a plain publication.
#![cfg(windows)]

use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::{JobKind, JobOutcome, WorkerIdentity},
    service_resources::WorkAllowance,
};
use airk_store::service::{
    ProjectLease,
    collection::{Collection, integrity::native_owner::NativeBoundaryUnavailable},
    data_scope,
    registry::ServiceRegistry,
};
use anyhow::{Context, Result, ensure};
use std::{fs, sync::Arc};

#[test]
fn plain_publication_refuses_native_owner_and_strict_reads_preserve_damage_reporting() -> Result<()>
{
    const FIRST: &[u8] = b"first physical retained input\n";
    const SECOND: &[u8] = b"second independent physical input\n";

    let fixture = tempfile::tempdir()?;
    let root = fixture.path().canonicalize()?;
    let source = root.join("source");
    let data = root.join("data");
    let control = root.join("control");
    fs::create_dir(&source)?;
    fs::write(source.join("a.txt"), FIRST)?;
    fs::write(source.join("b.txt"), SECOND)?;
    // Create fresh owner-only directories so the refusal comes from the
    // publication format after native boundary validation.
    airk_ipc::endpoint::create_root(&data)?;
    airk_ipc::endpoint::create_root(&control)?;

    let namespace = Incarnation::from_bytes([131; 16]);
    let project = airk_kernel::service_projects::registration(&source, &data, "f10b-process")?;
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    registry.register(&project)?;
    let bound = data_scope::bind(&data, &control, namespace)?;
    let mut lease = ProjectLease::acquire(&control, project.binding)?;
    let epoch = registry.admit_worker(&mut lease)?;
    let lease = Arc::new(lease);
    let identity = WorkerIdentity {
        service: namespace,
        worker: airk_kernel::service_broker::new_instance_id()?,
        project: project.binding,
        fencing_generation: epoch,
    };
    airk_kernel::service_execution::install(&data, identity)?;
    let kernel = airk_kernel::Kernel::open_service_collection_for_diagnostics(
        &source,
        Some(data.clone()),
        &project.collection,
    )?;
    kernel.configure_vectors(false)?;
    let job = registry.enqueue_internal(
        project.binding,
        namespace,
        JobKind::Index,
        airk_kernel::service_broker::new_instance_id()?,
    )?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("index claim")?;
    let allowance = WorkAllowance {
        id: Incarnation::from_bytes([132; 16]),
        identity,
        job: job.id,
        extraction_threads: 1,
        inference_threads: 1,
        working_memory_bytes: 256 << 20,
        background_io_bytes_per_second: 8 << 20,
        ttl_ms: 120_000,
    };
    airk_kernel::service_execution::activate(&allowance)?;
    let report = airk_kernel::service_execution::run(allowance, || kernel.index_service_sources())?;
    assert_eq!(report.indexed, 2);
    registry.complete_job(&lease, job.id, JobOutcome::Succeeded { revision: None })?;

    let collection = Collection::existing(&data, &project.root, &project.collection)?;
    let store = collection.selected_store()?;
    let refusal = collection
        .arm_native_owner(&mut registry, lease, &bound, identity)
        .err()
        .context("plain publication was admitted as a native owner")?;
    ensure!(
        refusal.is::<NativeBoundaryUnavailable>() && refusal.chain().count() == 1,
        "expected the plain publication refusal after boundary validation: {refusal:#}"
    );

    let scope = store
        .current_scope(&project.root, &project.collection)?
        .context("plain publication scope")?;
    let read = store.current_read(&scope)?;
    let revision = read.head().token()?;
    assert!(!read.private_query_eligible()?);
    let first = read.artifact("a.txt")?.context("first retained artifact")?;
    let second = read
        .artifact("b.txt")?
        .context("second retained artifact")?;
    assert_eq!(read.read_retained_source(&first)?, FIRST);
    assert_eq!(read.read_retained_source(&second)?, SECOND);
    let retained = first.retained.as_ref().context("retained source witness")?;
    let digest: Sha256Digest = retained.object.parse()?;
    drop(read);
    let writer = store.lock()?;
    let database = rusqlite::Connection::open_with_flags(
        store.directory().join(airk_store::index::DATABASE_FILE),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    assert_eq!(
        database.execute(
            "UPDATE payloads SET body=zeroblob(length(body)) WHERE digest=?1",
            [digest.as_bytes().as_slice()],
        )?,
        1
    );
    drop(database);
    drop(writer);

    let reopened = store.current_read(&scope)?;
    assert_eq!(reopened.head().token()?, revision);
    assert!(reopened.read_retained_source(&first).is_err());
    assert_eq!(reopened.read_retained_source(&second)?, SECOND);
    assert_eq!(fs::read(source.join("a.txt"))?, FIRST);
    assert_eq!(fs::read(source.join("b.txt"))?, SECOND);
    Ok(())
}

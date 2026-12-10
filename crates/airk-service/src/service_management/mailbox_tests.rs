// SPDX-License-Identifier: Apache-2.0
use super::{
    ControlMethod, Envelope, ManagementReply,
    mailbox::{self, Event, Turn},
};
use airk_core::identity::Sha256Digest;
use std::{sync::mpsc::TrySendError, time::Instant};

fn request(method: ControlMethod) -> Envelope {
    let (tx, _rx) = tokio::sync::oneshot::channel();
    Envelope::Request(Box::new(method), ManagementReply::Control(tx), None)
}

#[test]
fn blocked_maintenance_preserves_fifo_capacity_and_its_completion_slot() {
    let (sender, inbox) = mailbox::channel(2);
    let job = Sha256Digest::from_bytes([3; 32]);
    assert!(
        sender
            .try_send(request(ControlMethod::RequestEpoch))
            .is_ok()
    );
    assert!(
        sender
            .try_send(request(ControlMethod::Job { id: job }))
            .is_ok()
    );
    let Event::Request(observation) = inbox.next(mailbox::WaitFor::Maintenance, None) else {
        panic!("missing committed read")
    };
    assert!(
        matches!(&observation.request, Envelope::Request(method, ..) if matches!(**method, ControlMethod::Job {id} if id == job))
    );
    assert!(matches!(
        sender.try_send(request(ControlMethod::RequestEpoch)),
        Err(TrySendError::Full(_))
    ));
    inbox.settle_observation(Some(observation));
    assert!(matches!(
        inbox.next(mailbox::WaitFor::Maintenance, Some(Instant::now())),
        Event::Timeout
    ));
    inbox.completion().return_owner(Turn::WorkerStopped);
    assert!(matches!(
        inbox.next(mailbox::WaitFor::Maintenance, None),
        Event::Maintenance(Turn::WorkerStopped)
    ));
    assert!(
        matches!(inbox.try_recv(), Ok(Envelope::Request(method, ..)) if matches!(*method, ControlMethod::RequestEpoch))
    );
    assert!(
        matches!(inbox.try_recv(), Ok(Envelope::Request(method, ..)) if matches!(*method, ControlMethod::Job {id} if id == job))
    );
    drop(sender);
    assert!(matches!(
        inbox.next(mailbox::WaitFor::Requests, None),
        Event::Closed
    ));
}

#[test]
fn retirement_draft_after_restart_waits_for_the_writable_registry() -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::CatalogOperation,
        catalog_setup::SetupSource,
        catalog_source_change::IndexRetirementReason,
        catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
        identity::Incarnation,
        service::{ControlResponse, ProjectRegistration, RequestKey},
    };
    use airk_host::catalog_test_fixture::{authority_one, reviewed_index};
    use std::sync::atomic::AtomicUsize;

    let dir = tempfile::tempdir()?;
    let base = dir.path().canonicalize()?;
    let root = base.join("control");
    let previous = Incarnation::from_bytes([11; 16]);
    let current = Incarnation::from_bytes([12; 16]);
    let mut registry = authority_one(&root, previous)?;
    let old_lease = airk_store::service::ServiceLease::acquire(&root)?;
    registry.record_service_instance(&old_lease, previous)?;
    let project = ProjectRegistration::new(
        base.join("source").to_str().unwrap().into(),
        base.join("storage").to_str().unwrap().into(),
        "retirement".into(),
    )?;
    reviewed_index(
        &mut registry,
        &project,
        vec![SetupSource {
            canonical_path: project.root.clone(),
            aliases: Vec::new(),
            owner: true,
        }],
        36,
    )?;
    let index = registry
        .catalog_index_for_binding(project.binding)?
        .unwrap();
    drop(registry);
    drop(old_lease);

    let lease = airk_store::service::ServiceLease::acquire(&root)?;
    let mut registry = super::ServiceRegistry::open(&root, current)?;
    registry.record_service_instance(&lease, current)?;
    airk_host::install_layout::record_registry_root(&lease, registry.incarnation()?)?;
    let (namespace, epoch) = registry.request_epoch()?;
    assert_eq!(registry.recorded_service_instance()?, Some(current));
    assert_eq!(namespace, previous);
    let key = RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([144; 16]),
    };
    let revision = registry.catalog_state()?.unwrap().revision;
    let selection = SourceMutationDraftSelection {
        key: key.clone(),
        expected_catalog_revision: revision,
        index_id: index.id,
        change: SourceMutationSelection::RetireIndex,
    };
    let stale = SourceMutationDraftSelection {
        expected_catalog_revision: revision.next()?,
        ..selection.clone()
    };
    let failure = super::registry_request(
        &mut registry,
        &root,
        ControlMethod::CatalogSourceMutationDraft { selection: stale },
        None,
    );
    assert!(
        matches!(failure, ControlResponse::Failure { code } if code == "invalid_registry_request")
    );
    let raw = airk_host::service_logs::export_raw(&root)?;
    let diagnostic: serde_json::Value = serde_json::from_slice(&raw)?;
    assert_eq!(diagnostic["kind"], "service_error");
    assert_eq!(diagnostic["operation"], "catalog_source_mutation_draft");
    assert_eq!(diagnostic["failure"]["code"], "invalid_registry_request");
    assert_eq!(
        diagnostic["failure"]["detail"]["chain"],
        format!(
            "0: native source draft index review\n1: source review catalog changed (saved revision {}, requested {}, namespace matches true, active true, authority 1, policy 0)\n",
            revision.get(),
            revision.next()?.get()
        )
    );
    // The receiver is in the same state as the actor during an exclusive
    // maintenance turn. No other process can invalidate this saved observation.
    let registry = Ok(registry);
    let observations = super::observation::SavedObservations::new(&registry, None, current);
    let mut registry = registry?;
    let (sender, inbox) = mailbox::channel(2);
    let submit = |method| {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let entry = Envelope::Request(Box::new(method), ManagementReply::Control(tx), None);
        assert!(sender.try_send(entry).is_ok());
        rx
    };
    let mut rx = submit(ControlMethod::CatalogSourceMutationDraft { selection });
    let mut status = submit(ControlMethod::CatalogPolicyStatus { index_id: index.id });
    let pending = AtomicUsize::new(2);
    let Event::Request(next) = inbox.next(mailbox::WaitFor::Maintenance, Some(Instant::now()))
    else {
        anyhow::bail!("committed policy status was unavailable during maintenance");
    };
    inbox.settle_observation(observations.serve(&root, next, &pending, false));
    if let Ok(premature) = rx.try_recv() {
        anyhow::bail!(
            "source draft answered during maintenance: {}",
            serde_json::to_string(&premature)?
        );
    }
    assert!(
        matches!(status.try_recv()?, ControlResponse::CatalogPolicyStatus {
        index_id, snapshot: None, job: None,
    } if index_id == index.id)
    );
    assert!(matches!(
        inbox.next(mailbox::WaitFor::Maintenance, Some(Instant::now())),
        Event::Timeout
    ));
    let Event::Request(next) = inbox.next(mailbox::WaitFor::Requests, Some(Instant::now())) else {
        anyhow::bail!("draft lost its original mailbox slot");
    };
    let Envelope::Request(method, reply, _) = next.request else {
        anyhow::bail!("expected the original draft");
    };
    let response = super::registry_request(&mut registry, &root, *method, None);
    assert!(reply.send(response).is_ok());
    let reply = rx.try_recv()?;
    let ControlResponse::CatalogSourceMutationDraft { draft } = reply else {
        anyhow::bail!(
            "source draft refused on the returned owner: {}",
            serde_json::to_string(&reply)?
        );
    };
    draft.validate()?;
    assert_eq!(draft.request.key, key);
    assert_eq!(draft.request.expected_catalog_revision, revision);
    assert_eq!(
        draft.request.operation,
        CatalogOperation::RetireIndex {
            id: index.id,
            expected_definition_revision: index.definition_revision,
            expected_source_revision: index.source_revision,
            reason: IndexRetirementReason::Explicit,
        },
    );
    assert_eq!(registry.catalog_state()?.unwrap().revision, revision);
    assert!(registry.is_registered(project.binding)?);
    assert!(
        registry
            .catalog_receipt(draft.request.caller, &key)?
            .is_none()
    );
    Ok(())
}

#[test]
fn retirement_preflight_records_typed_and_generic_registry_refusals() -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::{CatalogEntity, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES},
        identity::Incarnation,
        index_catalog::QueryProjectId,
        service::ControlResponse,
    };

    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?.join("control");
    let namespace = Incarnation::from_bytes([37; 16]);
    drop(airk_host::catalog_test_fixture::authority_one(
        &root, namespace,
    )?);
    let mut registry = super::ServiceRegistry::open_saved(&root)?;
    let future_revision = registry.catalog_state()?.unwrap().revision.next()?;
    let cases = [
        (
            ControlMethod::CatalogDetail {
                entity: CatalogEntity::Project {
                    id: QueryProjectId::from_identity(namespace),
                },
                expected_catalog_revision: Some(future_revision),
            },
            "catalog_detail",
            "catalog_revision_changed",
            "read requested catalog entity",
        ),
        (
            ControlMethod::CatalogPage {
                request: CatalogPageRequest {
                    kind: CatalogKind::Indexes,
                    index_id: None,
                    project_id: None,
                    after: None,
                    expected_catalog_revision: Some(future_revision),
                    limit: 1,
                    max_bytes: MAX_PAGE_BYTES,
                },
            },
            "catalog_page",
            "catalog_revision_changed",
            "read requested catalog page",
        ),
        (
            ControlMethod::RequestEpoch,
            "request_epoch",
            "invalid_registry_request",
            "obtain current request epoch",
        ),
    ];
    for (method, operation, expected, _) in &cases {
        let response = super::registry_request(&mut registry, &root, method.clone(), None);
        assert!(
            matches!(response, ControlResponse::Failure { code } if code == *expected),
            "{operation}"
        );
    }
    let raw = airk_host::service_logs::export_raw(&root)?;
    let lines = std::str::from_utf8(&raw)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(lines.len(), 3);
    for (row, (_, operation, code, context)) in lines.iter().zip(cases) {
        assert_eq!(row["operation"], operation);
        assert_eq!(row["failure"]["code"], code);
        let cause = row["failure"]["detail"]["chain"].as_str().unwrap();
        assert!(cause.starts_with(&format!("0: {context}\n1: ")), "{cause}");
    }
    Ok(())
}

#[test]
fn four_seconds_in_the_mailbox_preserves_the_read_dispatch_budget() {
    use std::time::Duration;

    let (sender, inbox) = mailbox::channel(1);
    let id = Sha256Digest::from_bytes([5; 32]);
    assert!(sender.try_send(request(ControlMethod::Job { id })).is_ok());
    let Event::Request(queued) = inbox.next(mailbox::WaitFor::Maintenance, None) else {
        panic!("status should be eligible during maintenance");
    };
    let after_gate_delay = queued.admitted + Duration::from_millis(4173);
    assert_eq!(
        queued.observation_deadline(after_gate_delay) - after_gate_delay,
        Duration::from_millis(500)
    );
    let after_admission = queued.admitted + Duration::from_secs(6);
    assert!(queued.observation_deadline(after_admission) < after_admission);
    inbox.settle_observation(None);
}

#[tokio::test]
async fn catalog_start_transfers_the_open_registry_without_reopening_it() -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::{CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES},
        identity::Incarnation,
        service::ControlResponse,
    };
    use airk_kernel::service_broker::{Broker, BrokerLimits};
    use std::sync::{Arc, Mutex};

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?.join("control");
    let instance = Incarnation::from_bytes([24; 16]);
    let mut registry = airk_host::catalog_test_fixture::authority_one(&root, instance)?;
    let lease = Arc::new(airk_store::service::ServiceLease::acquire(&root)?);
    registry.record_service_instance(&lease, instance)?;
    airk_host::install_layout::record_registry_root(&lease, registry.incarnation()?)?;
    let state = registry.catalog_state()?.expect("active fixture catalog");
    let gate = airk_catalog_control::catalog_admission::NativeCatalogAdmission::new(
        instance,
        state.namespace,
        state.revision,
        1,
    )?;
    let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
    let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
        root.clone(),
        instance,
        log.clone(),
    )?;
    let supervisor = airk_supervisor::project_supervisor::Supervisor::start(
        root.clone(),
        instance,
        Arc::new(Mutex::new(Broker::new(instance, BrokerLimits::service())?)),
        sources.process_id.clone(),
        sources.telemetry_complete.clone(),
        log.clone(),
        lease.clone(),
        airk_supervisor::runtime_metadata::project_worker_hooks(),
    )?;
    let control = supervisor.catalog_control(gate.clone())?;
    let initialization_lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("service-1.4.initialize.lock"))?;
    initialization_lock.try_lock()?;
    // A second open cannot acquire the initialization lock. The same
    // already authenticated connection must reach the metadata owner.
    let management = super::Management::start_with_catalog(
        root,
        instance,
        sources.wake_handle(),
        log,
        lease,
        Some(super::CatalogBinding {
            gate,
            control,
            registry,
        }),
        None,
    )?;
    let page = management
        .request(ControlMethod::CatalogPage {
            request: CatalogPageRequest {
                kind: CatalogKind::Projects,
                index_id: None,
                project_id: None,
                after: None,
                expected_catalog_revision: Some(state.revision),
                limit: 8,
                max_bytes: MAX_PAGE_BYTES,
            },
        })
        .await;
    drop(initialization_lock);
    assert!(matches!(page, ControlResponse::CatalogPage { page, .. }
        if page.revision == state.revision && page.items.is_empty()));
    Ok(())
}

#[tokio::test]
async fn wal_job_observation_does_not_wait_for_catalog_reconciliation() -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::{CatalogOperation, CatalogRequest},
        catalog_setup::SetupSource,
        identity::Incarnation,
        index_catalog::QueryProjectId,
        service::{ControlResponse, JobKind, ProjectRegistration, RequestKey},
    };
    use airk_kernel::service_broker::{Broker, BrokerLimits};
    use airk_store::service::{ServiceLease, registry::ServiceRegistry};
    use std::{
        sync::{Arc, Mutex, mpsc::sync_channel},
        time::Duration,
    };

    let owner = tempfile::tempdir()?;
    let root = owner.path().canonicalize()?.join("control");
    let instance = Incarnation::from_bytes([71; 16]);
    drop(airk_host::catalog_test_fixture::authority_one(
        &root, instance,
    )?);
    let lease = Arc::new(ServiceLease::acquire(&root)?);
    let mut registry = ServiceRegistry::open_for_service(&lease, instance)?;
    registry.record_service_instance(&lease, instance)?;
    airk_host::install_layout::record_registry_root(&lease, registry.incarnation()?)?;
    let source = owner.path().canonicalize()?.join("source");
    let data = owner.path().canonicalize()?.join("data");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&data)?;
    let registration = ProjectRegistration::new(
        source.to_str().unwrap().into(),
        data.to_str().unwrap().into(),
        "job-wal".into(),
    )?;
    airk_host::catalog_test_fixture::reviewed_index(
        &mut registry,
        &registration,
        vec![SetupSource {
            canonical_path: registration.root.clone(),
            aliases: vec![],
            owner: true,
        }],
        72,
    )?;
    let (namespace, epoch) = registry.request_epoch()?;
    let key = |seed| RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([seed; 16]),
    };
    let job = registry.enqueue(registration.binding, instance, &key(73), JobKind::Inspect)?;
    let catalog = registry.catalog_state()?.expect("active fixture catalog");
    let gate = airk_catalog_control::catalog_admission::NativeCatalogAdmission::new(
        instance,
        namespace,
        catalog.revision,
        1,
    )?;
    let (log, _logs) = airk_host::service_logs::Log::start(root.clone(), instance);
    let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
        root.clone(),
        instance,
        log.clone(),
    )?;
    let supervisor = airk_supervisor::project_supervisor::Supervisor::start(
        root.clone(),
        instance,
        Arc::new(Mutex::new(Broker::new(instance, BrokerLimits::service())?)),
        sources.process_id.clone(),
        sources.telemetry_complete.clone(),
        log.clone(),
        lease.clone(),
        airk_supervisor::runtime_metadata::project_worker_hooks(),
    )?;
    let control = supervisor.catalog_control(gate.clone())?;
    let (entered, maintenance) = sync_channel(1);
    let (release, held) = sync_channel::<()>(1);
    let management = super::Management::start_with_catalog(
        root.clone(),
        instance,
        sources.wake_handle(),
        log,
        lease,
        Some(super::CatalogBinding {
            gate: gate.clone(),
            control,
            registry,
        }),
        Some(Box::new(move || {
            let _ = entered.send(());
            let _ = held.recv();
        })),
    )?;
    let _release_on_unwind = release;
    maintenance.recv_timeout(Duration::from_secs(15))?;

    let mut writer = ServiceRegistry::open(&root, instance)?;
    let request = CatalogRequest {
        caller: instance,
        key: key(74),
        expected_catalog_revision: catalog.revision,
        operation: CatalogOperation::CreateProject {
            id: QueryProjectId::from_identity(Incarnation::from_bytes([75; 16])),
            name: "Concurrent WAL catalog commit".into(),
        },
    };
    let digest = writer.catalog_preview(&request)?.identity()?;
    let saved = writer.catalog_apply(&request, digest)?;
    assert_ne!(saved.catalog_revision, catalog.revision);
    assert_eq!(gate.catalog_clock().unwrap().revision, catalog.revision);

    let connection = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
    let mode: String = connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    assert_eq!(mode, "wal");
    connection.execute_batch("BEGIN IMMEDIATE")?;
    let expected = ControlResponse::Job {
        job: ServiceRegistry::open_saved(&root)?.job(job.id)?,
    };
    let observed = management.request(ControlMethod::Job { id: job.id }).await;
    assert_eq!(
        serde_json::to_value(observed)?,
        serde_json::to_value(expected)?
    );
    connection.execute_batch("ROLLBACK")?;
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
use super::{
    ControlMethod, ControlResponse, Envelope, Management, ManagementReply,
    mailbox::{self, Event, Turn},
};
use airk_core::identity::Sha256Digest;
use std::{
    sync::mpsc::TrySendError,
    time::{Duration, Instant},
};

fn request(method: ControlMethod) -> Envelope {
    let (tx, _rx) = tokio::sync::oneshot::channel();
    Envelope::Request(Box::new(method), ManagementReply::Control(tx), None)
}

/// Whether to repeat a saved read. The service contract gives one read 500 ms
/// and lets the caller repeat it after `registry_busy`. A loaded computer uses
/// up that time without any lock. A refusal that came sooner fails here.
fn read_again(response: &ControlResponse, asked: Instant, until: Instant) -> bool {
    let busy = matches!(response, ControlResponse::Retry(retry) if retry.code == "registry_busy");
    let waited = asked.elapsed();
    assert!(
        !busy || waited >= Duration::from_millis(500),
        "a saved read was refused after {waited:?}, before its time was over"
    );
    busy && Instant::now() < until
}

impl Management {
    /// The answer to a saved read, or its last refusal. A test that holds
    /// maintenance or a writer across the call still proves that the read waits
    /// for neither, because such a read is refused every time.
    pub(super) async fn answer(&self, method: ControlMethod) -> ControlResponse {
        let until = Instant::now() + airk_host::test_support::scaled_wait(Duration::from_secs(30));
        loop {
            let asked = Instant::now();
            let response = self.request(method.clone()).await;
            if !read_again(&response, asked, until) {
                return response;
            }
        }
    }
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    let dir = airk_host::test_support::tempdir()?;
    let base = dir.path().canonicalize()?;
    let root = base.join("control");
    let previous = Incarnation::from_bytes([11; 16]);
    let current = Incarnation::from_bytes([12; 16]);
    let mut registry = authority_one(&root, previous)?;
    let old_lease = airk_store::service::ServiceLease::acquire(&root)?;
    registry.record_service_instance(&old_lease, previous)?;
    std::fs::create_dir(base.join("source"))?;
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
        matches!(failure, ControlResponse::Failure { code } if code == "catalog_revision_changed")
    );
    let raw = airk_host::service_logs::export_raw(&root)?;
    let diagnostic: serde_json::Value = serde_json::from_slice(&raw)?;
    assert_eq!(diagnostic["kind"], "service_error");
    assert_eq!(diagnostic["operation"], "catalog_source_mutation_draft");
    assert_eq!(diagnostic["failure"]["code"], "catalog_revision_changed");
    assert_eq!(
        diagnostic["failure"]["detail"]["chain"],
        format!(
            "0: native source draft index review\n1: source review catalog changed (saved revision {}, requested {})\n2: catalog_revision_changed\n",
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
    let pending = AtomicUsize::new(1);
    let until = Instant::now() + airk_host::test_support::scaled_wait(Duration::from_secs(30));
    let status = loop {
        let asked = Instant::now();
        let mut status = submit(ControlMethod::CatalogPolicyStatus { index_id: index.id });
        pending.fetch_add(1, Ordering::AcqRel);
        let Event::Request(next) = inbox.next(mailbox::WaitFor::Maintenance, Some(Instant::now()))
        else {
            anyhow::bail!("committed policy status was unavailable during maintenance");
        };
        inbox.settle_observation(observations.serve(&root, next, &pending, false));
        let status = status.try_recv()?;
        if !read_again(&status, asked, until) {
            break status;
        }
    };
    if let Ok(premature) = rx.try_recv() {
        anyhow::bail!(
            "source draft answered during maintenance: {}",
            serde_json::to_string(&premature)?
        );
    }
    assert!(matches!(status, ControlResponse::CatalogPolicyStatus {
        index_id, snapshot: None, job: None,
    } if index_id == index.id));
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
    let ControlResponse::CatalogSourceMutationDraft { draft, .. } = reply else {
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

    let dir = airk_host::test_support::tempdir()?;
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
        queued.observation_deadline(after_gate_delay, true) - after_gate_delay,
        Duration::from_millis(500)
    );
    let after_admission = queued.admitted + Duration::from_secs(6);
    assert!(queued.observation_deadline(after_admission, true) < after_admission);
    inbox.settle_observation(None);
}

#[test]
fn receipt_reconciliation_keeps_the_owner_budget() {
    use airk_core::{identity::Incarnation, service::RequestKey};
    use std::time::Duration;

    let (sender, inbox) = mailbox::channel(1);
    let caller = Incarnation::from_bytes([90; 16]);
    assert!(
        sender
            .try_send(request(ControlMethod::CatalogReceipt {
                caller,
                key: RequestKey {
                    namespace: caller,
                    epoch: 1,
                    nonce: caller,
                },
            }))
            .is_ok()
    );
    let Event::Request(queued) = inbox.next(mailbox::WaitFor::Maintenance, None) else {
        panic!("saved receipt lookup should be eligible during maintenance");
    };
    let admitted = queued.admitted;
    assert_eq!(
        queued.observation_deadline(admitted, true) - admitted,
        Duration::from_millis(500),
    );
    inbox.settle_observation(Some(queued));
    let Event::Request(queued) = inbox.next(mailbox::WaitFor::Requests, None) else {
        panic!("reconciliation lost its slot");
    };
    assert_eq!(
        queued.observation_deadline(admitted, false) - admitted,
        Duration::from_secs(2),
    );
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

    let directory = airk_host::test_support::tempdir()?;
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
        sources.telemetry_complete.clone(),
        sources.continuity(),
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
            eyes: airk_store::service::registry::catalog::look::eyes_here(),
            on_missing_retired: None,
        }),
        None,
    )?;
    let page = management
        .answer(ControlMethod::CatalogPage {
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
async fn wal_committed_reads_do_not_wait_for_catalog_reconciliation() -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::{
            CatalogEntity, CatalogItem, CatalogKind, CatalogOperation, CatalogPageRequest,
            CatalogRequest,
        },
        catalog_setup::{IndexSetupSelection, SetupSource},
        identity::Incarnation,
        index_catalog::QueryProjectId,
        service::{ControlResponse, JobKind, ProjectRegistration, RequestKey},
        service_configuration::{ConfigurationRequest, ProjectConfiguration},
        service_maintenance::{RepairOperation, RepairRequest, RepairSelection},
    };
    use airk_kernel::service_broker::{Broker, BrokerLimits};
    use airk_store::service::{ServiceLease, registry::ServiceRegistry};
    use std::{
        sync::{Arc, Mutex, mpsc::sync_channel},
        time::Duration,
    };

    let owner = airk_host::test_support::tempdir()?;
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
    let folder = airk_host::catalog_test_fixture::reviewed_index(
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
    let binding = registration.binding;
    let job = registry.enqueue(binding, instance, &key(73), JobKind::Inspect)?;
    let index = registry
        .catalog_index_for_binding(binding)?
        .expect("fixture index")
        .id;
    let catalog = registry.catalog_state()?.expect("active fixture catalog");
    let setup_source = owner.path().canonicalize()?.join("setup-source");
    std::fs::create_dir(&setup_source)?;
    let setup_data = owner.path().canonicalize()?.join("setup-data");
    let gate = airk_catalog_control::catalog_admission::NativeCatalogAdmission::new(
        instance,
        namespace,
        catalog.revision,
        1,
    )?;
    // Match resident startup, which writes the start record before serving
    // requests. The asynchronous writer may not have opened the ring yet.
    let (log, _logs) =
        airk_host::service_logs::ResidentStart::prepare(root.clone(), instance).start();
    let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
        root.clone(),
        instance,
        log.clone(),
    )?;
    let supervisor = airk_supervisor::project_supervisor::Supervisor::start(
        root.clone(),
        instance,
        Arc::new(Mutex::new(Broker::new(instance, BrokerLimits::service())?)),
        sources.telemetry_complete.clone(),
        sources.continuity(),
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
            eyes: airk_store::service::registry::catalog::look::eyes_here(),
            on_missing_retired: None,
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
        operation: CatalogOperation::CreateGroup {
            id: QueryProjectId::from_identity(Incarnation::from_bytes([75; 16])),
            name: "Concurrent WAL catalog commit".into(),
            rules: folder.rules(),
        },
    };
    let digest = writer.catalog_preview(&request)?.identity()?;
    let saved = writer.catalog_apply(&request, digest)?;
    writer.pause(binding, true)?;
    let config = writer.enqueue_configuration(
        binding,
        instance,
        &key(86),
        &ConfigurationRequest {
            prepare: false,
            incarnation: instance,
            settings: Sha256Digest::from_bytes([87; 32]),
            configuration: ProjectConfiguration::Detail {
                level: airk_core::extraction::IndexDetail::Balanced,
            },
        },
        Sha256Digest::from_bytes([78; 32]),
    )?;
    let plan = writer.create_maintenance_plan(
        instance,
        &key(77),
        &RepairRequest {
            selection: RepairSelection::Selected(vec![binding]),
            operation: RepairOperation::Verify,
        },
        1,
        Sha256Digest::from_bytes([78; 32]),
    )?;
    assert_ne!(saved.catalog_revision, catalog.revision);
    assert_eq!(gate.catalog_clock().unwrap().revision, catalog.revision);

    let connection = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
    let mode: String = connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    assert_eq!(mode, "wal");
    connection.execute_batch("BEGIN IMMEDIATE")?;
    let expected = ControlResponse::Job {
        job: ServiceRegistry::open_saved(&root)?.job(job.id)?,
    };
    let observed = management.answer(ControlMethod::Job { id: job.id }).await;
    assert_eq!(
        serde_json::to_value(observed)?,
        serde_json::to_value(expected)?
    );
    let request = CatalogPageRequest {
        kind: CatalogKind::Memberships,
        index_id: None,
        project_id: None,
        after: None,
        expected_catalog_revision: Some(saved.catalog_revision),
        limit: 32,
        max_bytes: 8192,
    };
    let expected = ServiceRegistry::open_saved(&root)?.catalog_page(&request)?;
    assert_eq!(expected.revision, saved.catalog_revision);
    assert_eq!(
        expected.items.len(),
        2,
        "the fixture group and the group of the concurrent commit"
    );
    let current_revision = saved.catalog_revision;
    let observed = management
        .answer(ControlMethod::CatalogPage {
            request: request.clone(),
        })
        .await;
    let ControlResponse::CatalogPage { page, .. } = observed else {
        anyhow::bail!(
            "committed membership page unavailable: {}",
            serde_json::to_value(observed)?
        );
    };
    assert_eq!(page, expected);
    let stale = CatalogPageRequest {
        expected_catalog_revision: Some(catalog.revision),
        ..request
    };
    assert!(matches!(
        management.answer(ControlMethod::CatalogPage { request: stale }).await,
        ControlResponse::Failure { code } if code == "catalog_revision_changed"
    ));
    let new_project = QueryProjectId::from_identity(Incarnation::from_bytes([75; 16]));
    let detail = management
        .answer(ControlMethod::CatalogDetail {
            entity: CatalogEntity::Project { id: new_project },
            expected_catalog_revision: Some(current_revision),
        })
        .await;
    assert!(
        matches!(detail, ControlResponse::CatalogDetail { detail, .. }
            if detail.revision == current_revision
                && matches!(&detail.item, Some(CatalogItem::Project(project)) if project.id == new_project)
        )
    );
    let receipt = management
        .answer(ControlMethod::CatalogReceipt {
            caller: instance,
            key: key(74),
        })
        .await;
    assert!(
        matches!(receipt, ControlResponse::CatalogReceipt { receipt: Some(receipt), fence: None }
            if receipt == saved
        )
    );
    let progress = management
        .answer(ControlMethod::Progress { project: binding })
        .await;
    assert!(matches!(progress, ControlResponse::Progress {
        project_paused: Some(true), pending_job: Some(pending), queued_jobs, ..
    } if pending.id == job.id && queued_jobs.iter().any(|queued| queued.id == job.id)));
    let console = management
        .answer(ControlMethod::Console {
            after: None,
            revision: None,
            limit: 32,
        })
        .await;
    assert!(matches!(console, ControlResponse::Console { page }
        if page.projects.len() == 1 && page.projects[0].project.paused
            && page.projects[0].failed_observations.is_empty()
    ));
    let accepted = management
        .answer(ControlMethod::RequestReceipt {
            caller: instance,
            key: key(73),
            project: Some(binding),
        })
        .await;
    assert!(
        matches!(accepted, ControlResponse::RequestReceipt { job: Some(accepted), expired: false, .. }
            if accepted.id == job.id
        )
    );

    let setup = IndexSetupSelection {
        key: key(79),
        expected_catalog_revision: current_revision,
        name: "New WAL fixture index".into(),
        primary_root: setup_source.to_str().unwrap().into(),
        data_root: setup_data.to_str().unwrap().into(),
        collection: "new-wal-fixture".into(),
        additional_roots: vec![],
        setup_watch: false,
        exclusions: vec![],
        generated_files: None,
    };
    // Each named surface must still reach its canonical response while both
    // maintenance and a WAL writer remain held.
    for (method, expected_status) in [
        (
            ControlMethod::CatalogContext {
                host: Sha256Digest::from_bytes([80; 32]),
                key: Sha256Digest::from_bytes([81; 32]),
                expected_catalog_revision: Some(current_revision),
            },
            "catalog_detail",
        ),
        (
            ControlMethod::CatalogHostContext {
                key: Sha256Digest::from_bytes([81; 32]),
                expected_catalog_revision: Some(current_revision),
            },
            "catalog_host_context",
        ),
        (
            ControlMethod::CatalogLegacyBinding {
                project: binding,
                expected_catalog_revision: Some(current_revision),
            },
            "catalog_legacy_binding",
        ),
        (
            ControlMethod::CatalogPolicyStatus { index_id: index },
            "catalog_policy_status",
        ),
        (
            ControlMethod::CatalogIndexRetirementEvidence { index_id: index },
            "catalog_index_retirement_evidence",
        ),
        (
            ControlMethod::CatalogIndexSetupDraft { selection: setup },
            "catalog_index_setup_draft",
        ),
        (
            ControlMethod::CatalogIndexSetupReceipt {
                caller: airk_ipc::endpoint::caller_identity()?,
                key: key(79),
            },
            "catalog_index_setup_receipt",
        ),
        (
            ControlMethod::CatalogReceipt {
                caller: instance,
                key: key(83),
            },
            "catalog_receipt",
        ),
        (
            ControlMethod::ConfigurationResult { id: config.id },
            "configuration",
        ),
        (ControlMethod::Plan { id: plan.id }, "plan"),
        (
            ControlMethod::PlanItems {
                id: plan.id,
                after: None,
                limit: 16,
            },
            "plan_items",
        ),
        (
            ControlMethod::Projects {
                after: None,
                revision: None,
                limit: 16,
            },
            "projects",
        ),
        (
            ControlMethod::Events {
                project: None,
                cursor: None,
                limit: 16,
            },
            "events",
        ),
        (
            ControlMethod::Maintenance { project: binding },
            "maintenance",
        ),
        (ControlMethod::Watch { project: binding }, "watch"),
        (ControlMethod::Inspection { project: binding }, "inspection"),
        (
            ControlMethod::InactiveConsole {
                after: None,
                revision: None,
                limit: 16,
            },
            "console",
        ),
        (ControlMethod::Logs { limit: 16 }, "logs"),
    ] {
        let label = serde_json::to_value(&method)?;
        let response = management.answer(method).await;
        if let ControlResponse::Logs { page } = &response {
            assert!(
                page.records.iter().any(|record| record.instance == instance
                    && record.kind == airk_core::service_logs::LogKind::ServiceStarted),
                "the saved Logs read omitted the resident startup record: {page:?}"
            );
        }
        let response = serde_json::to_value(response)?;
        assert_eq!(response["status"], expected_status, "{label}: {response}");
    }
    let missing = management
        .answer(ControlMethod::CatalogSourceChangeObservation {
            begin_operation: Incarnation::from_bytes([84; 16]),
        })
        .await;
    assert!(
        matches!(missing, ControlResponse::Failure { code } if code == "invalid_registry_request")
    );

    connection.execute_batch("ROLLBACK")?;
    Ok(())
}

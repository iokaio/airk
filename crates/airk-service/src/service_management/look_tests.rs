// SPDX-License-Identifier: Apache-2.0
//! A registered folder on a drive that does not answer. The drive is stood in
//! for by the eyes that every look goes through, so the test decides when it
//! answers.
use super::{CatalogBinding, Management};
use airk_catalog_control::{
    catalog_admission::NativeCatalogAdmission, catalog_authority::OpenConnectRequest,
};
use airk_core::{
    agent_availability::AgentAvailability,
    catalog_management::{
        CatalogEntity, CatalogItem, CatalogKind, CatalogOperation, CatalogPageRequest,
        CatalogRequest, CatalogRevisionChanged, MAX_PAGE_BYTES,
    },
    group_rules::{GroupRuleDraft, RuleMode},
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, QueryProjectId},
    location_selection::Location,
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    service::{ControlMethod, ControlResponse, RequestKey},
};
use airk_kernel::service_broker::{Broker, BrokerLimits};
use airk_store::service::{
    ServiceLease,
    registry::{
        ServiceRegistry,
        catalog::look::{Eyes, eyes_here},
        source_scope_retryable,
    },
};
use anyhow::{Context, Result};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, mpsc};

mod unfinished_setup;
mod untracked_folders;

const INSTANCE: Incarnation = Incarnation::from_bytes([31; 16]);

#[tokio::test]
async fn confirmed_missing_retirement_purges_usage_before_the_metadata_turn_finishes() -> Result<()>
{
    #[cfg(not(target_os = "linux"))]
    use airk_catalog_control::catalog_source_change_control::NativeMissingSourceEvent;
    use airk_core::{agent_usage::UtcDay, usage::ClientFamily};
    use airk_store::service::agent_usage::{AgentUsageFile, Batch, CallKey, Calls};

    let usage_owner = airk_host::test_support::tempdir()?;
    let directory = usage_owner.path().canonicalize()?;
    let milliseconds = std::time::UNIX_EPOCH.elapsed()?.as_millis().try_into()?;
    let day = UtcDay::from_unix_ms(milliseconds);
    let (reply, mut settled) = mpsc::unbounded_channel();
    let usage = AgentUsageFile::new(&directory);
    let (log, _logs) = airk_host::service_logs::Log::start(directory.clone(), INSTANCE);
    let retire = crate::service_runtime::usage_retirement_for_test(directory, log);
    let service = Service::with_retirement_observer(
        eyes_here(),
        Some(Arc::new(move |folder| {
            retire(folder);
            let _ = reply.send(folder);
        })),
    )?;
    let folder = service.folders[0];
    let detail = service
        .saved()?
        .catalog_detail(&CatalogEntity::Index { id: folder }, None)?;
    let Some(CatalogItem::Index(index)) = detail.item else {
        anyhow::bail!("fixture index absent");
    };
    let binding = index.backing.binding;
    // The native watcher reports with the current worker and watch generations.
    // The initial index worker can change both while the test seeds usage.
    #[cfg(target_os = "linux")]
    service
        ._sources
        .set_missing_reporter(service.management.missing_reporter())?;
    let response = service
        .management
        .request(ControlMethod::ConfigureWatch {
            project: binding,
            enabled: true,
        })
        .await;
    assert!(
        matches!(response, ControlResponse::Watch { .. }),
        "{}",
        serde_json::to_string(&response)?
    );
    #[cfg(not(target_os = "linux"))]
    let watch = service.saved()?.watch(binding)?;
    let search = |folder| CallKey {
        day,
        agent: ClientFamily::Codex,
        tool: "search".into(),
        folder,
    };
    usage
        .save(
            day,
            &Batch {
                counted: [Some(folder), None]
                    .into_iter()
                    .map(|folder| {
                        (
                            search(folder),
                            Calls {
                                calls: 1,
                                failed: 0,
                            },
                        )
                    })
                    .collect(),
                ..Batch::default()
            },
        )
        .expect("seed the usage database");
    let source = PathBuf::from(&index.backing.root);
    let fixture = service._owner.path().canonicalize()?;
    assert!(source.starts_with(fixture));
    std::fs::rename(&source, source.with_extension("missing"))?;
    #[cfg(not(target_os = "linux"))]
    {
        let event = NativeMissingSourceEvent::observed(
            &service.saved()?,
            binding,
            watch.project.fencing_generation,
            watch.configuration_epoch,
        )?
        .context("no confirmed missing source")?;
        assert!(
            service
                .management
                .missing_reporter()
                .try_report(event)
                .is_ok()
        );
    }
    let retired = tokio::time::timeout(Duration::from_secs(30), settled.recv())
        .await?
        .context("no retirement completion")?;
    assert_eq!(retired, folder);
    let stored = usage.read(day).expect("read counts after retirement");
    assert_eq!(
        stored.periods[0],
        [(
            (ClientFamily::Codex, "search".into(), None),
            Calls {
                calls: 1,
                failed: 0
            }
        )]
        .into()
    );
    assert!(!service.saved()?.is_registered(binding)?);
    Ok(())
}

/// The owner of the registry and the supervisor of a service with two folders
/// that agents may read.
struct Service {
    management: Management,
    gate: NativeCatalogAdmission,
    folders: [IndexId; 2],
    nonces: AtomicUsize,
    _supervisor: airk_supervisor::project_supervisor::Supervisor,
    _sources: airk_supervisor::source_supervisor::SourceSupervisor,
    root: PathBuf,
    _owner: tempfile::TempDir,
}

impl Service {
    fn start(eyes: Eyes) -> Result<Self> {
        Self::with_retirement_observer(eyes, None)
    }

    fn with_retirement_observer(
        eyes: Eyes,
        on_missing_retired: Option<super::MissingRetired>,
    ) -> Result<Self> {
        Self::with_folders(eyes, on_missing_retired, &[40, 80], None)
    }

    fn with_folders(
        eyes: Eyes,
        on_missing_retired: Option<super::MissingRetired>,
        seeds: &[u8],
        initial_resources: Option<airk_core::service_resources::ResourceConfiguration>,
    ) -> Result<Self> {
        let owner = airk_host::test_support::tempdir()?;
        let base = owner.path().canonicalize()?;
        let root = base.join("control");
        drop(airk_host::catalog_test_fixture::authority_one(
            &root, INSTANCE,
        )?);
        let lease = Arc::new(ServiceLease::acquire(&root)?);
        let mut registry = ServiceRegistry::open_for_service(&lease, INSTANCE)?;
        registry.record_service_instance(&lease, INSTANCE)?;
        airk_host::install_layout::record_registry_root(&lease, registry.incarnation()?)?;
        let mut folders = Vec::new();
        for &seed in seeds {
            let data = base.join(format!("folder-{seed}-data"));
            std::fs::create_dir(&data)?;
            airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
            let folder = airk_host::catalog_test_fixture::empty_folder(&mut registry, &base, seed)?;
            folders.push(folder.index_id);
        }
        if let Some(configuration) = initial_resources {
            airk_host::service_resource_policy::save(&root, &configuration)?;
            // The test opens workers by reading. Initial setup jobs would
            // already occupy the places before the first read.
            for project in registry.bindings()? {
                registry.pause(project, true)?;
                while let Some(job) = registry.pending_job_observation(project)? {
                    registry.cancel_pending(job.id)?;
                }
            }
        }
        let rows = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
        for folder in &folders {
            airk_store::service::registry::catalog::save_agent_access(&rows, *folder)?;
        }
        drop(rows);
        let catalog = registry.catalog_state()?.context("active catalog")?;
        let gate = NativeCatalogAdmission::new(INSTANCE, catalog.namespace, catalog.revision, 1)?;
        let (log, _) = airk_host::service_logs::Log::start(root.clone(), INSTANCE);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            root.clone(),
            INSTANCE,
            log.clone(),
        )?;
        let supervisor = airk_supervisor::project_supervisor::Supervisor::start(
            root.clone(),
            INSTANCE,
            Arc::new(Mutex::new(Broker::new(INSTANCE, BrokerLimits::service())?)),
            sources.telemetry_complete.clone(),
            sources.continuity(),
            log.clone(),
            lease.clone(),
            airk_supervisor::runtime_metadata::project_worker_hooks(),
        )?;
        let control = supervisor.catalog_control(gate.clone())?;
        let management = Management::start_with_catalog(
            root.clone(),
            INSTANCE,
            sources.wake_handle(),
            log,
            lease,
            Some(CatalogBinding {
                gate: gate.clone(),
                control,
                registry,
                eyes,
                on_missing_retired,
            }),
            None,
        )?;
        Ok(Self {
            management,
            gate,
            folders: [folders[0], folders[1]],
            nonces: AtomicUsize::new(100),
            _supervisor: supervisor,
            _sources: sources,
            root,
            _owner: owner,
        })
    }

    async fn administrative_grant(
        &self,
        project: airk_core::service::ProjectBinding,
    ) -> Result<airk_supervisor::project_supervisor::NativeAdministrativeRead> {
        self.management
            .request_administrative_read(project, Instant::now() + Duration::from_secs(3))
            .await
    }

    fn saved(&self) -> Result<ServiceRegistry> {
        ServiceRegistry::open_saved(&self.root)
    }

    /// The connection of an agent to a folder, as its read asks for it.
    fn agent(&self, folder: IndexId) -> Result<OpenConnectRequest> {
        let catalog = self.saved()?.catalog_state()?.context("active catalog")?;
        let nonce = self.nonces.fetch_add(1, Ordering::Relaxed) as u8;
        let selection_ref = SelectionScopeRef {
            owner: SelectionOwnerKind::Agent,
            grant_nonce: Incarnation::from_bytes([nonce; 16]),
            service_instance: INSTANCE,
            scope_identity: Sha256Digest::from_bytes([7; 32]),
            catalog_revision: catalog.revision,
        };
        self.gate.register_selection(&selection_ref)?;
        Ok(OpenConnectRequest {
            selection_ref,
            namespace: catalog.namespace,
            index_id: folder,
            member: None,
        })
    }

    fn record(&self, folder: IndexId) -> Result<AgentAvailability> {
        let detail = (self.saved()?)
            .catalog_detail(&CatalogEntity::Availability { index_id: folder }, None)?;
        match detail.item {
            Some(CatalogItem::Availability(record)) => Ok(record),
            other => anyhow::bail!("{other:?}"),
        }
    }

    /// The owner reviews the folder's availability and applies what the review
    /// says. The reply of the first step that does not succeed is returned.
    async fn allow(&self, folder: IndexId, enabled: bool) -> Result<ControlResponse> {
        let (request, response) = self.review(folder, enabled).await?;
        let ControlResponse::CatalogPreview { preview_digest, .. } = response else {
            return Ok(response);
        };
        Ok(self.apply(request, preview_digest).await)
    }

    async fn review(
        &self,
        folder: IndexId,
        enabled: bool,
    ) -> Result<(CatalogRequest, ControlResponse)> {
        let record = self.record(folder)?;
        self.preview(CatalogOperation::SetAgentAvailability {
            id: folder,
            expected_revision: Some(record.revision),
            enabled,
            exclusions: Vec::new(),
        })
        .await
    }

    async fn preview(
        &self,
        operation: CatalogOperation,
    ) -> Result<(CatalogRequest, ControlResponse)> {
        let saved = self.saved()?;
        let (namespace, epoch) = saved.saved_request_epoch()?;
        let nonce = self.nonces.fetch_add(1, Ordering::Relaxed) as u8;
        let request = CatalogRequest {
            caller: INSTANCE,
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([nonce; 16]),
            },
            expected_catalog_revision: saved.catalog_state()?.context("catalog")?.revision,
            operation,
        };
        drop(saved);
        let method = ControlMethod::CatalogPreview {
            request: request.clone(),
        };
        Ok((request, self.management.request(method).await))
    }

    async fn apply(
        &self,
        request: CatalogRequest,
        preview_digest: Sha256Digest,
    ) -> ControlResponse {
        self.management
            .request(ControlMethod::CatalogApply {
                request,
                preview_digest,
            })
            .await
    }
}

/// Eyes that tell when they are asked and see only once the drive answers.
fn held_eyes() -> (Eyes, mpsc::UnboundedReceiver<()>, Arc<Semaphore>) {
    let (told, asked) = mpsc::unbounded_channel();
    let drive = Arc::new(Semaphore::new(0));
    let answers = drive.clone();
    let eyes: Eyes = Arc::new(move |wanted, deadline| {
        let _ = told.send(());
        let (answers, eyes) = (answers.clone(), eyes_here());
        Box::pin(async move {
            tokio::time::timeout_at(deadline.into(), answers.acquire())
                .await
                .ok()?
                .ok()?
                .forget();
            eyes(wanted, deadline).await
        })
    });
    (eyes, asked, drive)
}

/// The status and the code of a reply; a reply itself may carry a secret.
fn told(response: &ControlResponse) -> String {
    let reply = serde_json::to_value(response).unwrap_or_default();
    format!("{} {}", reply["status"], reply["code"])
}

fn applied(response: &ControlResponse) {
    assert!(
        matches!(response, ControlResponse::CatalogApplied { .. }),
        "{}",
        told(response)
    );
}

async fn full_administrative_places() -> Result<(
    Service,
    [airk_supervisor::project_supervisor::NativeAdministrativeConnection; 2],
    airk_core::service::ProjectBinding,
)> {
    use airk_core::{service_resources::ResourceConfiguration, usage::ClientFamily};

    let service = Service::with_folders(
        eyes_here(),
        None,
        &[40, 80, 120],
        Some(ResourceConfiguration {
            memory_bytes: Some(2 << 30),
            ..Default::default()
        }),
    )?;
    let [first, second, third] = service
        .saved()?
        .bindings()?
        .try_into()
        .expect("three fixtures");
    let resources = service._supervisor.resource_status();
    assert!(
        matches!(resources, ControlResponse::Resources { observation, .. } if observation.resident_limit == 2)
    );
    let first = service
        .administrative_grant(first)
        .await?
        .connect(ClientFamily::Unknown)
        .await?;
    let second = service
        .administrative_grant(second)
        .await?
        .connect(ClientFamily::Unknown)
        .await?;
    let census_by = Instant::now() + Duration::from_secs(2);
    loop {
        let census = service._supervisor.resource_status();
        if matches!(&census, ControlResponse::Resources { observation, .. } if observation.resident_workers == 2)
        {
            break;
        }
        // The public resource census is cached before the actor grants the
        // connection. Wait for its next sample while both pipes stay open.
        anyhow::ensure!(
            Instant::now() < census_by,
            "{}",
            serde_json::to_value(census)?
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_ne!(first.key().worker, second.key().worker);
    Ok((service, [first, second], third))
}

#[tokio::test]
async fn administrative_read_reclaims_a_resident_place_when_a_connection_closes() -> Result<()> {
    use airk_core::usage::ClientFamily;

    let (service, [first, second], third) = full_administrative_places().await?;
    let setup = service.administrative_grant(third);
    tokio::pin!(setup);
    match tokio::time::timeout(Duration::from_millis(150), &mut setup).await {
        Err(_) => {}
        Ok(Err(error)) => {
            anyhow::bail!("admission refused while both native connections were open: {error:#}")
        }
        Ok(Ok(_)) => anyhow::bail!("admission succeeded while both native connections were open"),
    }
    let retired = first.key().worker;
    drop(first);
    let third = tokio::time::timeout(Duration::from_secs(3), setup)
        .await??
        .connect(ClientFamily::Unknown)
        .await?;
    assert_ne!(third.key().worker, second.key().worker);
    assert!(second.reusable(second.key()));
    // A reap receipt for an administrative owner can be forgotten after
    // its charge is released. The old project's lease is free.
    drop(airk_store::service::ProjectLease::acquire(
        &service.root,
        retired.project,
    )?);
    Ok(())
}

fn administrative_settings(project: airk_core::service::ProjectBinding) -> ControlMethod {
    use airk_core::native_reads::{NativeRead, SettingsView};

    ControlMethod::NativeRead {
        project,
        request: NativeRead::Settings {
            view: SettingsView::ScanLimits,
            cursor: None,
            max_bytes: 48 << 10,
        },
        usage_client: airk_core::usage::ClientFamily::Unknown,
    }
}

#[tokio::test]
async fn administrative_read_refuses_within_the_control_pipe_budget() -> Result<()> {
    let (service, _held, third) = full_administrative_places().await?;
    let (mut client, mut server) = tokio::io::duplex(4096);
    let pool = crate::native_admin_connections::NativeAdministrativePool::default();
    let method = administrative_settings(third);
    let budget = crate::ipc::control::response_budget(&method);
    let started = Instant::now();
    let serving = async {
        let answer = crate::service_runtime::native_administrative_read(
            &mut server,
            &pool,
            &service.management,
            &service.gate,
            crate::local_ipc::caller_identity()?,
            method,
        )
        .await?
        .context("busy administrative read did not give a refusal")?;
        crate::local_ipc::write_message(&mut server, &answer, budget).await
    };
    let answered = crate::local_ipc::read_message::<_, ControlResponse>(&mut client, budget);
    let (_, answer) = tokio::try_join!(
        async {
            tokio::time::timeout_at((started + budget).into(), serving)
                .await
                .context("busy administrative read exceeded the control-pipe budget")?
        },
        answered
    )?;
    assert!(
        matches!(answer, Some(ControlResponse::Failure { code }) if code == "native_administrative_connection_rebind")
    );
    assert!(started.elapsed() < budget);
    eprintln!("busy administrative refusal took {:?}", started.elapsed());
    Ok(())
}

#[tokio::test]
async fn administrative_read_drops_its_demand_when_the_control_pipe_closes() -> Result<()> {
    use airk_core::usage::ClientFamily;
    use std::task::Poll;

    let (service, [first, _second], third) = full_administrative_places().await?;
    let identity = first.key().worker;
    let (client, mut server) = tokio::io::duplex(4096);
    let pool = crate::native_admin_connections::NativeAdministrativePool::default();
    let serving = crate::service_runtime::native_administrative_read(
        &mut server,
        &pool,
        &service.management,
        &service.gate,
        crate::local_ipc::caller_identity()?,
        administrative_settings(third),
    );
    tokio::pin!(serving);
    std::future::poll_fn(|cx| {
        assert!(serving.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    drop(client);
    let answer = tokio::time::timeout(Duration::from_millis(500), &mut serving)
        .await
        .context("the departed read still waited for a resident place")??;
    assert!(answer.is_none(), "the closed pipe should receive no reply");
    drop(first);
    let current = service
        .administrative_grant(identity.project)
        .await?
        .connect(ClientFamily::Unknown)
        .await?;
    assert_eq!(
        current.key().worker,
        identity,
        "a departed client displaced the idle owner"
    );
    Ok(())
}

/// An agent connects to a folder while a registered drive does not answer.
/// Everybody else goes on: the owner withholds that folder and the other one,
/// and an owner's connection still gets through the supervisor.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_drive_that_hangs_during_a_connection_holds_up_nobody_else() -> Result<()> {
    let (eyes, mut asked, drive) = held_eyes();
    let service = Arc::new(Service::start(eyes)?);
    let [one, two] = service.folders;
    let connect = |request| {
        let service = service.clone();
        tokio::spawn(async move {
            let read =
                airk_supervisor::project_supervisor::ResidentRead::new(Duration::from_secs(30));
            service
                .management
                .connect_open(request, read.demand())
                .await
        })
    };
    let hanging = connect(service.agent(one)?);
    asked.recv().await.context("the connection looks")?;

    let binding = service.saved()?.bindings()?[1];
    let owner = service.administrative_grant(binding);
    tokio::time::timeout(Duration::from_secs(12), owner)
        .await
        .context("the supervisor waited for the drive")??;
    let busy = Instant::now();
    applied(&service.allow(two, false).await?);
    applied(&service.allow(one, false).await?);
    assert!(busy.elapsed() < Duration::from_secs(12));
    assert!(!hanging.is_finished());
    assert!(!service.record(one)?.enabled && !service.record(two)?.enabled);

    // The drive answers. The connection finds the catalog that is there now.
    drive.add_permits(1);
    let moved = hanging.await?.err().context("the catalog moved")?;
    assert!(moved.is::<CatalogRevisionChanged>(), "{moved:#}");

    // Agents are let in again and connect, each with a look before it.
    drive.add_permits(100);
    applied(&service.allow(one, true).await?);
    connect(service.agent(one)?).await??;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_group_show_waits_for_a_drive_while_group_list_uses_the_saved_rows() -> Result<()> {
    let (eyes, mut asked, drive) = held_eyes();
    let service = Arc::new(Service::start(eyes)?);
    let index_id = service.folders[0];
    let source = service.saved()?.catalog_page(&CatalogPageRequest {
        kind: CatalogKind::Sources,
        index_id: Some(index_id),
        project_id: None,
        expected_catalog_revision: None,
        after: None,
        limit: 1,
        max_bytes: MAX_PAGE_BYTES,
    })?;
    let [CatalogItem::Source(source)] = source.items.as_slice() else {
        anyhow::bail!("fixture source missing");
    };
    let group = QueryProjectId::from_identity(Incarnation::from_bytes([29; 16]));
    let (request, response) = service
        .preview(CatalogOperation::CreateGroup {
            id: group,
            name: "reviewed".into(),
            rules: vec![GroupRuleDraft {
                at: Location {
                    index_id,
                    source_root_id: source.id,
                    path: String::new(),
                },
                mode: RuleMode::Subtree,
            }],
        })
        .await?;
    let ControlResponse::CatalogPreview { preview_digest, .. } = response else {
        anyhow::bail!("{}", told(&response));
    };
    applied(&service.apply(request, preview_digest).await);

    let page = |project_id| ControlMethod::CatalogPage {
        request: CatalogPageRequest {
            kind: CatalogKind::Memberships,
            index_id: None,
            project_id,
            after: None,
            expected_catalog_revision: None,
            limit: 8,
            max_bytes: MAX_PAGE_BYTES,
        },
    };
    let check = page(Some(group));
    let owner = service.clone();
    let until = tokio::time::Instant::now() + airk_core::service::REGISTRY_OBSERVATION_REPLY_BUDGET;
    let pending = tokio::spawn(async move { owner.management.request(check).await });
    tokio::time::timeout_at(until, asked.recv())
        .await?
        .context("group show did not ask for a look")?;
    let saved = tokio::time::timeout_at(until, service.management.request(page(None))).await?;
    assert!(matches!(saved, ControlResponse::CatalogPage { .. }));
    let missing = tokio::time::timeout_at(until, pending).await??;
    assert!(matches!(missing, ControlResponse::Retry(retry) if retry.code == "registry_busy"));

    drive.add_permits(1);
    let live = service.management.request(page(Some(group))).await;
    assert!(
        matches!(live, ControlResponse::CatalogPage { .. }),
        "{}",
        told(&live)
    );
    Ok(())
}

#[tokio::test]
async fn optional_exclusions_are_known_before_group_membership_pagination() -> Result<()> {
    let service = Service::start(eyes_here())?;
    let mut indexes = service.folders;
    indexes.sort();
    let mut whole = Vec::new();
    let mut excluded = None;
    for index_id in indexes {
        let sources = service.saved()?.catalog_page(&CatalogPageRequest {
            kind: CatalogKind::Sources,
            index_id: Some(index_id),
            project_id: None,
            expected_catalog_revision: None,
            after: None,
            limit: 1,
            max_bytes: MAX_PAGE_BYTES,
        })?;
        let [CatalogItem::Source(source)] = sources.items.as_slice() else {
            anyhow::bail!("fixture source missing");
        };
        let at = Location {
            index_id,
            source_root_id: source.id,
            path: String::new(),
        };
        whole.push(GroupRuleDraft {
            at: at.clone(),
            mode: RuleMode::Subtree,
        });
        if index_id == indexes[1] {
            std::fs::create_dir(PathBuf::from(&source.canonical_path).join("archive"))?;
            excluded = Some(GroupRuleDraft {
                at: Location {
                    path: "archive".into(),
                    ..at
                },
                mode: RuleMode::Exclude,
            });
        }
    }
    for (seed, name, extra) in [
        (25, "Whole folders", None),
        (26, "Folders with exclusions", excluded),
    ] {
        let expects_probe = extra.is_some();
        let group = QueryProjectId::from_identity(Incarnation::from_bytes([seed; 16]));
        let (request, response) = service
            .preview(CatalogOperation::CreateGroup {
                id: group,
                name: name.into(),
                rules: whole.iter().cloned().chain(extra).collect(),
            })
            .await?;
        let ControlResponse::CatalogPreview { preview_digest, .. } = response else {
            anyhow::bail!("{}", told(&response));
        };
        applied(&service.apply(request, preview_digest).await);

        let mut observed = None;
        let reply = service
            .management
            .request_guarded_with_look(
                ControlMethod::CatalogPage {
                    request: CatalogPageRequest {
                        kind: CatalogKind::Memberships,
                        index_id: None,
                        project_id: Some(group),
                        after: None,
                        expected_catalog_revision: None,
                        limit: 1,
                        max_bytes: MAX_PAGE_BYTES,
                    },
                },
                None,
                Some(&mut observed),
            )
            .await;
        let ControlResponse::CatalogPage { page, .. } = reply else {
            anyhow::bail!("{}", told(&reply));
        };
        let [CatalogItem::Membership(member)] = page.items.as_slice() else {
            anyhow::bail!("fixture first member missing");
        };
        assert_eq!(member.index_id, indexes[0]);
        assert!(
            member
                .rules
                .iter()
                .all(|rule| rule.mode == RuleMode::Subtree)
        );
        assert!(page.continuation.is_some());
        assert_eq!(observed.is_some(), expects_probe);
    }
    Ok(())
}

/// The drive never answers. The connection expires, and the caller may ask
/// again. So does a review or a change that lets agents read a folder: it has
/// changed nothing. A change that withholds a folder asks no drive at all.
#[tokio::test]
async fn only_a_change_that_lets_agents_read_waits_for_a_drive() -> Result<()> {
    let looks = Arc::new(AtomicUsize::new(0));
    let sees = Arc::new(AtomicUsize::new(0));
    let eyes: Eyes = {
        let (looks, sees) = (looks.clone(), sees.clone());
        Arc::new(move |wanted, deadline| {
            looks.fetch_add(1, Ordering::SeqCst);
            assert!(deadline > Instant::now());
            let sees = (sees.load(Ordering::SeqCst) > 0).then(eyes_here);
            Box::pin(async move { sees?(wanted, deadline).await })
        })
    };
    let service = Service::start(eyes)?;
    let [one, two] = service.folders;
    let request = service.agent(one)?;
    let read = airk_supervisor::project_supervisor::ResidentRead::new(Duration::from_secs(30));
    let expired = service
        .management
        .connect_open(request, read.demand())
        .await
        .err()
        .context("no drive answered")?;
    assert!(source_scope_retryable(&expired), "{expired:#}");
    assert_eq!(looks.load(Ordering::SeqCst), 1);

    applied(&service.allow(one, false).await?);
    applied(&service.allow(two, false).await?);
    assert_eq!(
        looks.load(Ordering::SeqCst),
        1,
        "a withheld folder was looked at"
    );

    let before = service.record(one)?;
    let (_, busy) = service.review(one, true).await?;
    assert!(
        matches!(&busy, ControlResponse::Retry(retry) if retry.code == "registry_busy"),
        "{}",
        told(&busy)
    );
    // The drive leaves between the review and the change.
    sees.store(1, Ordering::SeqCst);
    let (request, reviewed) = service.review(one, true).await?;
    let ControlResponse::CatalogPreview { preview_digest, .. } = reviewed else {
        anyhow::bail!("{}", told(&reviewed));
    };
    sees.store(0, Ordering::SeqCst);
    let busy = service.apply(request.clone(), preview_digest).await;
    assert!(
        matches!(&busy, ControlResponse::Failure { code } if code == "registry_busy"),
        "{}",
        told(&busy)
    );
    assert_eq!(service.record(one)?, before);
    // The same request succeeds once the drive is back.
    sees.store(1, Ordering::SeqCst);
    applied(&service.apply(request.clone(), preview_digest).await);
    assert!(service.record(one)?.enabled);
    // Whoever asks again what became of it needs no drive for the answer.
    sees.store(0, Ordering::SeqCst);
    let looked = looks.load(Ordering::SeqCst);
    applied(&service.apply(request, preview_digest).await);
    assert_eq!(looks.load(Ordering::SeqCst), looked);
    assert_ne!(service.record(one)?.revision, CatalogRevision::INITIAL);
    Ok(())
}

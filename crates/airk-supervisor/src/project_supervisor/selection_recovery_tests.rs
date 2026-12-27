// SPDX-License-Identifier: Apache-2.0
//! Selection recovery through the production supervisor and project worker.
use super::*;
use airk_core::{
    SearchQuery,
    catalog_fences::{FencePlan, FencePreparation, WorkerDrainObligation},
    catalog_management::{CatalogOperation, CatalogRequest},
    catalog_setup::{
        IndexSetupSelection, SetupAdditionalRoot, SetupExclusionSelection, SetupSource,
    },
    catalog_source_change::IndexRetirementReason,
    catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
    identity::Sha256Digest,
    index_catalog::{IndexId, PathScope},
    service::{
        ControlMethod, JobKind, JobOutcome, JobRecord, JobState, ProjectRegistration, RequestKey,
    },
    service_configuration::{ConfigurationRequest, ProjectConfiguration},
};
use airk_kernel::Kernel;
use std::{fs, path::PathBuf};

struct Fixture {
    _owner: tempfile::TempDir,
    control: PathBuf,
    service: Incarnation,
    registration: ProjectRegistration,
    registry: ServiceRegistry,
}

impl Fixture {
    fn new(additional: bool) -> Result<Self> {
        Self::with_exclusion(additional, additional)
    }

    fn with_exclusion(additional: bool, excluded: bool) -> Result<Self> {
        let owner = airk_host::test_support::tempdir()?;
        let control = owner.path().join("control");
        let (source, data, extra) = (
            owner.path().join("source"),
            owner.path().join("data"),
            owner.path().join("extra"),
        );
        for path in [&source, &data, &extra] {
            fs::create_dir(path)?;
        }
        fs::write(source.join("main.txt"), "quartz beacon\n")?;
        fs::write(extra.join("extra.txt"), "quartz beacon\n")?;
        let service = new_instance_id()?;
        let registry = airk_host::catalog_test_fixture::authority_one(&control, service)?;
        let control = control.canonicalize()?;
        let registration = airk_kernel::service_projects::registration(&source, &data, "notes")?;
        let sources = vec![SetupSource {
            owner: true,
            canonical_path: registration.root.clone(),
            aliases: Vec::new(),
        }];
        fs::write(source.join("excluded.txt"), "quartz excluded\n")?;
        let mut fixture = Self {
            _owner: owner,
            control,
            service,
            registration,
            registry,
        };
        if additional {
            let mut selection = fixture.selection()?;
            selection.additional_roots.push(SetupAdditionalRoot {
                alias: "extra".into(),
                path: extra
                    .canonicalize()?
                    .to_str()
                    .context("fixture path")?
                    .into(),
            });
            if excluded {
                selection.exclusions.push(SetupExclusionSelection {
                    root: None,
                    kind: PathScope::Exact,
                    path: "excluded.txt".into(),
                });
            }
            fixture.add(selection)?;
        } else {
            // A historical index can omit roots.json and generated-files.json.
            airk_host::catalog_test_fixture::reviewed_folder(
                &mut fixture.registry,
                &fixture.registration,
                sources,
                76,
            )?;
            airk_store::service::data_scope::bind(
                &data,
                &fixture.control,
                fixture.registry.incarnation()?,
            )?;
            drop(fixture.kernel()?);
        }
        Ok(fixture)
    }

    fn key(&self) -> Result<RequestKey> {
        let (namespace, epoch) = self.registry.saved_request_epoch()?;
        Ok(RequestKey {
            namespace,
            epoch,
            nonce: new_instance_id()?,
        })
    }

    fn selection(&self) -> Result<IndexSetupSelection> {
        Ok(IndexSetupSelection {
            key: self.key()?,
            expected_catalog_revision: self
                .registry
                .catalog_state()?
                .context("catalog missing")?
                .revision,
            name: "notes".into(),
            primary_root: self.registration.root.clone(),
            data_root: self.registration.data_root.clone(),
            collection: self.registration.collection.clone(),
            additional_roots: Vec::new(),
            setup_watch: false,
            exclusions: Vec::new(),
            generated_files: None,
        })
    }

    fn setup(&mut self, method: ControlMethod) -> Result<ControlResponse> {
        airk_catalog_control::catalog_index_setup_control::execute(
            &mut self.registry,
            &self.control,
            &method,
        )?
        .context("setup request was not handled")
    }

    fn add(&mut self, selection: IndexSetupSelection) -> Result<()> {
        let ControlResponse::CatalogIndexSetupDraft { draft, .. } =
            self.setup(ControlMethod::CatalogIndexSetupDraft { selection })?
        else {
            anyhow::bail!("the folder was not reviewed")
        };
        let ControlResponse::CatalogIndexSetupApplied { receipt } =
            self.setup(ControlMethod::CatalogIndexSetupApply { draft })?
        else {
            anyhow::bail!("the folder was not added")
        };
        self.registration = receipt.request.registration;
        Ok(())
    }

    async fn add_again_with_new_name(&mut self, name: &str) -> Result<()> {
        self.remove()?;
        let mut selection = self.selection()?;
        // This is the default Add folder mapping, using the new name for both
        // the collection and the last component of its private storage.
        selection.name = name.into();
        selection.collection = name.into();
        selection.data_root = Path::new(&selection.data_root)
            .with_file_name(name)
            .to_str()
            .context("default new storage path")?
            .into();
        self.add(selection)?;
        drop(self.index(false).await?);
        self.check_search(false)
    }

    async fn index(&mut self, changed: bool) -> Result<Supervisor> {
        let worker = self.start()?;
        if let Some(index) = self
            .registry
            .catalog_index_for_binding(self.registration.binding)?
            && let Some(policy) = self.registry.catalog_policy_status(index.id)?
        {
            let job = self.registry.job(policy.job)?;
            assert_eq!(self.settled(&job).await?.state, JobState::Succeeded);
        }
        let job = self.enqueue(JobKind::Index)?;
        let finished = self.settled(&job).await?;
        assert_eq!(finished.state, JobState::Succeeded, "{finished:?}");
        if changed {
            self.save_limits().await?;
        }
        Ok(worker)
    }

    async fn save_limits(&mut self) -> Result<()> {
        let saved = self
            .registry
            .inspection(self.registration.binding)?
            .context("inspection missing")?;
        let path = Path::new(&self.registration.root).join("limits.json");
        let limits = airk_kernel::limits::ScanLimits {
            files: 31,
            ..Default::default()
        };
        fs::write(&path, serde_json::to_vec(&limits)?)?;
        let input = airk_kernel::service_configuration::prepare_input(&path, 65_536)?;
        let request = ConfigurationRequest {
            prepare: false,
            incarnation: saved.snapshot.incarnation,
            settings: saved
                .snapshot
                .settings_digest
                .context("settings digest missing")?,
            configuration: ProjectConfiguration::ScanLimits { input },
        };
        let job = self.registry.enqueue_configuration(
            self.registration.binding,
            new_instance_id()?,
            &self.key()?,
            &request,
            airk_host::runtime_pair::engine_identity()?,
        )?;
        let finished = self.settled(&job).await?;
        assert_eq!(finished.state, JobState::Succeeded, "{finished:?}");
        assert_eq!(
            self.registry.configuration_result(job.id)?,
            Some(serde_json::to_value(limits)?)
        );
        fs::remove_file(path)?;
        Ok(())
    }

    async fn exclude_after_index(&mut self) -> Result<()> {
        let worker = self.start()?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while self
            .registry
            .has_unsettled_work(self.registration.binding)?
        {
            ensure!(
                tokio::time::Instant::now() < deadline,
                "index did not settle before the exclusion review"
            );
            tokio::task::yield_now().await;
        }
        drop(worker);
        let index = self
            .registry
            .catalog_index_for_binding(self.registration.binding)?
            .context("indexed folder is missing")?;
        let owner = self
            .registry
            .catalog_index_sources(self.registration.binding)?
            .into_iter()
            .find(|root| root.original_root == self.registration.root)
            .context("primary source is missing")?;
        let selection = SourceMutationDraftSelection {
            key: self.key()?,
            expected_catalog_revision: self
                .registry
                .catalog_state()?
                .context("catalog missing")?
                .revision,
            index_id: index.id,
            change: SourceMutationSelection::TrimPath {
                source_root_id: owner.source_root_id,
                kind: PathScope::Exact,
                path: "excluded.txt".into(),
            },
        };
        let draft = airk_catalog_control::catalog_source_change_control::draft(
            &mut self.registry,
            &self.control,
            &selection,
        )?;
        self.apply_folder_change(
            &draft.request,
            draft.preview_digest,
            index.id,
            self.registration.binding,
        )?;
        let worker = self.start()?;
        let policy = self
            .registry
            .catalog_policy_status(index.id)?
            .context("exclusion policy missing")?;
        assert_eq!(
            self.settled(&self.registry.job(policy.job)?).await?.state,
            JobState::Succeeded
        );
        // Save an inspection after the exclusion has finished applying.
        let inspect = self.enqueue(JobKind::Inspect)?;
        assert_eq!(self.settled(&inspect).await?.state, JobState::Succeeded);
        drop(worker);
        Ok(())
    }

    fn prepare_folder_change(
        &mut self,
        request: &CatalogRequest,
        preview: Sha256Digest,
        id: IndexId,
        backing: ProjectBinding,
    ) -> Result<airk_core::catalog_fences::FenceIntent> {
        let plan = FencePlan::new(self.service, 1, vec![])?.with_worker_obligation(
            WorkerDrainObligation {
                index_id: id,
                backing,
                workers: vec![],
                providers: vec![],
            },
        )?;
        let FencePreparation::Prepared(intent) = self
            .registry
            .catalog_prepare_fence(request, preview, &plan)?
        else {
            anyhow::bail!("the change was not reviewed")
        };
        Ok(intent)
    }

    fn apply_folder_change(
        &mut self,
        request: &CatalogRequest,
        preview: Sha256Digest,
        id: IndexId,
        backing: ProjectBinding,
    ) -> Result<()> {
        let intent = self.prepare_folder_change(request, preview, id, backing)?;
        self.registry.catalog_record_fence_confirmations(
            request.caller,
            &request.key,
            intent.prepared_digest,
            &[],
        )?;
        self.registry
            .catalog_apply_fenced(request, preview, intent.prepared_digest)?;
        Ok(())
    }

    fn remove(&mut self) -> Result<()> {
        let index = self
            .registry
            .catalog_index_for_binding(self.registration.binding)?
            .context("folder disappeared before removal")?;
        let request = CatalogRequest {
            caller: new_instance_id()?,
            key: self.key()?,
            expected_catalog_revision: self
                .registry
                .catalog_state()?
                .context("catalog missing")?
                .revision,
            operation: CatalogOperation::RetireIndex {
                id: index.id,
                expected_definition_revision: index.definition_revision,
                expected_source_revision: index.source_revision,
                reason: IndexRetirementReason::Explicit,
            },
        };
        let preview = self.registry.catalog_preview(&request)?.identity()?;
        self.apply_folder_change(&request, preview, index.id, self.registration.binding)?;
        assert!(
            self.registry
                .catalog_index_for_binding(self.registration.binding)?
                .is_none()
        );
        Ok(())
    }

    fn collection(&self) -> PathBuf {
        Path::new(&self.registration.data_root)
            .join("collections-1.4")
            .join(&self.registration.collection)
    }

    fn start(&mut self) -> Result<Supervisor> {
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&self.control)?);
        self.registry
            .record_service_instance(&lease, self.service)?;
        let (log, _log_guard) =
            airk_host::service_logs::Log::start(self.control.clone(), self.service);
        Supervisor::start(
            self.control.clone(),
            self.service,
            Arc::new(Mutex::new(Broker::new(
                self.service,
                airk_kernel::service_broker::BrokerLimits::service(),
            )?)),
            Arc::new(std::sync::atomic::AtomicBool::new(true)),
            Default::default(),
            log,
            lease,
            crate::runtime_metadata::project_worker_hooks(),
        )
    }

    fn enqueue(&mut self, kind: JobKind) -> Result<JobRecord> {
        let (namespace, epoch) = self.registry.request_epoch()?;
        self.registry.enqueue(
            self.registration.binding,
            new_instance_id()?,
            &RequestKey {
                namespace,
                epoch,
                nonce: new_instance_id()?,
            },
            kind,
        )
    }

    async fn settled(&self, job: &JobRecord) -> Result<JobRecord> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            let record = self.registry.job(job.id)?;
            if !matches!(record.state, JobState::Pending | JobState::Running) {
                return Ok(record);
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "job did not settle: {record:?}"
            );
            tokio::task::yield_now().await;
        }
    }

    fn kernel(&self) -> Result<Kernel> {
        Kernel::open_service_collection(
            Path::new(&self.registration.root),
            Some(self.registration.data_root.clone().into()),
            &self.registration.collection,
        )
    }

    fn check_search(&self, additional: bool) -> Result<()> {
        let kernel = self.kernel()?;
        let policy = self
            .registry
            .catalog_index_for_binding(self.registration.binding)?
            .map(|index| self.registry.catalog_source_policy(index.id))
            .transpose()?
            .flatten();
        let hits = kernel
            .with_expected_source_policy(policy)?
            .refresh_service_snapshot()?
            .search(&SearchQuery {
                text: "quartz".into(),
                path_prefix: None,
                limit: 10,
                max_bytes: 4096,
            })?
            .hits;
        assert!(
            hits.iter()
                .any(|hit| hit.citation.path.ends_with("main.txt")),
            "{hits:?}"
        );
        assert_eq!(
            hits.iter()
                .any(|hit| hit.citation.path.ends_with("extra.txt")),
            additional
        );
        assert_eq!(
            hits.iter()
                .any(|hit| hit.citation.path.ends_with("excluded.txt")),
            !additional
        );
        Ok(())
    }
}

#[tokio::test]
async fn explicit_rebuild_repairs_the_selection_and_keeps_proved_settings() -> Result<()> {
    for additional in [false, true] {
        for (damage, earlier) in [
            ("truncated", JobKind::Index),
            ("empty manifest", JobKind::Inspect),
            ("missing manifest", JobKind::Reconcile),
            ("missing slot", JobKind::Verify),
        ] {
            let mut fixture = Fixture::new(additional)?;
            let project = fixture.registration.binding;
            drop(fixture.index(additional).await?);
            fixture.check_search(additional)?;
            let observed = fixture
                .registry
                .inspection(project)?
                .context("inspection missing")?;
            let active = fixture.collection().join("active.json");
            match damage {
                "truncated" => fs::write(&active, b"{\"version\":140,")?,
                "empty manifest" => fs::write(&active, b"")?,
                "missing manifest" => fs::remove_file(&active)?,
                "missing slot" => fs::remove_dir_all(
                    fixture
                        .collection()
                        .join("incarnations")
                        .join(observed.snapshot.incarnation.to_string()),
                )?,
                _ => unreachable!(),
            }
            let scope = project.to_string();
            let engine = airk_host::runtime_pair::engine_identity()?;
            for _ in 0..3 {
                fixture
                    .registry
                    .recovery_failed(&scope, engine, unix_ms()?)?;
            }
            assert_eq!(
                fixture.registry.recovery_budget(&scope, engine)?.failures,
                3
            );
            let ordinary = fixture.enqueue(earlier)?;
            assert_eq!(
                fixture.registry.recovery_budget(&scope, engine)?.failures,
                3
            );
            assert_eq!(fixture.registry.job(ordinary.id)?.state, JobState::Pending);
            let rebuild = fixture.enqueue(JobKind::Rebuild)?;
            assert_eq!(
                fixture.registry.recovery_budget(&scope, engine)?.failures,
                0
            );
            let worker = fixture.start()?;
            let settled = fixture.settled(&rebuild).await?;
            assert_eq!(
                settled.state,
                JobState::Succeeded,
                "{damage}, additional={additional}: {settled:?}"
            );
            let first = fixture.settled(&ordinary).await?;
            assert!(
                first.attempts > 0,
                "earlier {earlier:?} never reached its worker: {first:?}"
            );
            if earlier == JobKind::Index {
                let Some(JobOutcome::Succeeded {
                    revision: Some(before),
                }) = first.outcome
                else {
                    anyhow::bail!("Refresh ahead of Rebuild did not finish: {first:?}")
                };
                let Some(JobOutcome::Succeeded {
                    revision: Some(after),
                }) = settled.outcome
                else {
                    anyhow::bail!("Rebuild did not publish: {settled:?}")
                };
                assert_ne!(before.incarnation, after.incarnation);
            }
            drop(worker);
            fixture.check_search(additional)?;
            let after = fixture
                .registry
                .inspection(project)?
                .context("rebuilt inspection missing")?;
            assert_eq!(
                after.snapshot.settings_digest,
                observed.snapshot.settings_digest
            );
            assert_ne!(after.snapshot.incarnation, observed.snapshot.incarnation);
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_missing_collection_reports_what_to_do_without_recreating_its_policy() -> Result<()> {
    let mut fixture = Fixture::new(true)?;
    drop(fixture.index(true).await?);
    fs::remove_dir_all(fixture.collection())?;
    let rebuild = fixture.enqueue(JobKind::Rebuild)?;
    let worker = fixture.start()?;
    assert_eq!(
        fixture.settled(&rebuild).await?.outcome,
        Some(JobOutcome::Failed {
            code: "rebuild_index_storage_missing".into()
        })
    );
    drop(worker);
    assert!(!fixture.collection().try_exists()?);
    fixture.add_again_with_new_name("notes-again").await?;

    // The original name still has retained records. Use the just-built index
    // to exercise both ways of selecting that same visible name again.
    let built = fixture.collection();
    fixture.remove()?;
    let mut same_name = fixture.selection()?;
    same_name.name = fixture.registration.collection.clone();
    assert!(built.is_dir());
    let rejected = fixture
        .setup(ControlMethod::CatalogIndexSetupDraft {
            selection: same_name.clone(),
        })
        .err()
        .context("retained storage must not be assigned to a new index")?;
    assert_eq!(
        airk_catalog_control::catalog_index_setup_control::setup_refusal(&rejected),
        Some("index_setup_storage_retained")
    );
    let separate = fixture._owner.path().join("separate-storage");
    fs::create_dir(&separate)?;
    same_name.data_root = separate
        .canonicalize()?
        .to_str()
        .context("new storage path")?
        .into();
    fixture.add(same_name)?;
    drop(fixture.index(false).await?);
    fixture.check_search(false)?;
    Ok(())
}

#[tokio::test]
async fn empty_storage_without_owner_or_lock_reports_the_missing_index() -> Result<()> {
    for arrangement in ["empty directory", "owner missing", "lock missing"] {
        let mut fixture = Fixture::new(true)?;
        drop(fixture.index(true).await?);
        let collection = fixture.collection();
        let removed = fixture._owner.path().join("offline-index");
        fs::rename(&collection, &removed)?;
        fs::create_dir(&collection)?;
        if arrangement == "owner missing" {
            fs::write(collection.join("manifest.lock"), [])?;
            fs::create_dir(collection.join("incarnations"))?;
        } else if arrangement == "lock missing" {
            fs::copy(
                removed.join("service-owner.json"),
                collection.join("service-owner.json"),
            )?;
            fs::create_dir(collection.join("incarnations"))?;
        }
        let rebuild = fixture.enqueue(JobKind::Rebuild)?;
        let worker = fixture.start()?;
        assert_eq!(
            fixture.settled(&rebuild).await?.outcome,
            Some(JobOutcome::Failed {
                code: "rebuild_index_storage_missing".into()
            }),
            "{arrangement}"
        );
        drop(worker);
        assert!(
            !collection.join("active.json").try_exists()?,
            "{arrangement}"
        );
        assert!(removed.join("active.json").is_file(), "{arrangement}");
    }
    Ok(())
}

#[tokio::test]
async fn unproved_scan_limits_refuse_rebuild_and_a_new_name_can_be_indexed() -> Result<()> {
    let mut fixture = Fixture::new(true)?;
    drop(fixture.index(true).await?);
    let project = fixture.registration.binding;
    let index = fixture
        .registry
        .inspection(project)?
        .context("inspection missing")?;
    let limits_job = fixture
        .registry
        .latest_configuration(project)?
        .context("limits job missing")?;
    let db = rusqlite::Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
    assert_eq!(
        db.execute(
            "UPDATE service_configuration SET result=zeroblob(length(result)) WHERE job=?1",
            [limits_job.id.to_string()],
        )?,
        1
    );
    drop(db);
    fs::remove_dir_all(
        fixture
            .collection()
            .join("incarnations")
            .join(index.snapshot.incarnation.to_string()),
    )?;
    let active = fixture.collection().join("active.json");
    let before = fs::read(&active)?;
    let rebuild = fixture.enqueue(JobKind::Rebuild)?;
    let worker = fixture.start()?;
    assert_eq!(
        fixture.settled(&rebuild).await?.outcome,
        Some(JobOutcome::Failed {
            code: "rebuild_scan_limits_unverified".into()
        })
    );
    drop(worker);
    assert_eq!(fs::read(active)?, before);
    fixture.add_again_with_new_name("notes-again").await?;
    Ok(())
}

fn damage_selection(fixture: &Fixture, damage: &str) -> Result<()> {
    let observed = fixture
        .registry
        .inspection(fixture.registration.binding)?
        .context("inspection missing")?;
    let active = fixture.collection().join("active.json");
    match damage {
        "truncated" => fs::write(active, b"{\"version\":140,")?,
        "empty manifest" => fs::write(active, b"")?,
        "missing manifest" => fs::remove_file(active)?,
        "missing slot" => fs::remove_dir_all(
            fixture
                .collection()
                .join("incarnations")
                .join(observed.snapshot.incarnation.to_string()),
        )?,
        _ => unreachable!(),
    }
    Ok(())
}

#[tokio::test]
async fn a_reviewed_rebuild_plan_is_read_only_until_the_exact_damaged_action_starts() -> Result<()>
{
    use airk_core::service_maintenance::{
        ItemPhase, PlanPhase, RepairOperation, RepairRequest, RepairSelection,
    };

    for damage in [
        "truncated",
        "empty manifest",
        "missing manifest",
        "missing slot",
    ] {
        let mut fixture = Fixture::new(false)?;
        drop(fixture.index(false).await?);
        let project = fixture.registration.binding;
        damage_selection(&fixture, damage)?;
        let active = fixture.collection().join("active.json");
        let before = fs::read(&active).ok();
        let slots = fixture.collection().join("incarnations");
        let slot_count = fs::read_dir(&slots)?.count();
        let engine = airk_host::runtime_pair::engine_identity()?;
        for _ in 0..3 {
            fixture
                .registry
                .recovery_failed(&project.to_string(), engine, unix_ms()?)?;
        }
        let request = RepairRequest {
            selection: RepairSelection::Selected(vec![project]),
            operation: RepairOperation::Rebuild,
        };
        let key = fixture.key()?;
        let plan = fixture.registry.create_maintenance_plan(
            new_instance_id()?,
            &key,
            &request,
            unix_ms()?,
            engine,
        )?;
        assert_eq!(
            fixture
                .registry
                .recovery_budget(&project.to_string(), engine)?
                .failures,
            0
        );
        fixture.registry.advance_maintenance_plans(unix_ms()?)?;
        let page = fixture.registry.maintenance_plan_page(plan.id, None, 1)?;
        assert_eq!(page.plan.phase, PlanPhase::Ready, "{damage}");
        let item = &page.items[0];
        assert_eq!(item.phase, ItemPhase::Ready);
        assert!(item.inspection_job.is_none());
        assert!(item.inspection.as_ref().unwrap().snapshot.storage.is_none());
        assert_eq!(fs::read(&active).ok(), before);
        assert_eq!(fs::read_dir(&slots)?.count(), slot_count);
        let approved = fixture.registry.approve_maintenance_plan(
            plan.id,
            page.plan.preview_digest.context("no preview")?,
            false,
            unix_ms()?,
        )?;
        assert_eq!(approved.phase, PlanPhase::Running);
        fixture.registry.advance_maintenance_plans(unix_ms()?)?;
        let job_id = fixture
            .registry
            .maintenance_plan_page(plan.id, None, 1)?
            .items[0]
            .action_job
            .context("no action job")?;
        let job = fixture.registry.job(job_id)?;
        assert_eq!(job.kind, JobKind::Repair);
        let worker = fixture.start()?;
        let settled = fixture.settled(&job).await?;
        assert_eq!(settled.state, JobState::Succeeded, "{damage}: {settled:?}");
        drop(worker);
        let finished = fixture.registry.maintenance_plan(plan.id)?;
        assert_eq!(finished.counts.succeeded, 1);
        assert_eq!(finished.counts.failed, 0);
        let current = fixture
            .registry
            .inspection(project)?
            .context("rebuilt inspection missing")?;
        let page = fixture.registry.maintenance_plan_page(plan.id, None, 1)?;
        assert_eq!(current.job, job.id);
        assert_eq!(current.snapshot.publication, page.items[0].result_revision);
        assert_ne!(
            current.snapshot.incarnation,
            page.items[0]
                .inspection
                .as_ref()
                .context("reviewed inspection missing")?
                .snapshot
                .incarnation
        );
        fixture.check_search(false)?;
    }
    Ok(())
}

#[tokio::test]
async fn a_changed_damaged_selection_stales_the_preview_without_repairing_it() -> Result<()> {
    use airk_core::service_maintenance::{
        ItemPhase, RepairOperation, RepairRequest, RepairSelection,
    };

    let mut fixture = Fixture::new(false)?;
    drop(fixture.index(false).await?);
    damage_selection(&fixture, "truncated")?;
    let project = fixture.registration.binding;
    let request = RepairRequest {
        selection: RepairSelection::Selected(vec![project]),
        operation: RepairOperation::Rebuild,
    };
    let key = fixture.key()?;
    let engine = airk_host::runtime_pair::engine_identity()?;
    let plan = fixture.registry.create_maintenance_plan(
        new_instance_id()?,
        &key,
        &request,
        unix_ms()?,
        engine,
    )?;
    fixture.registry.advance_maintenance_plans(unix_ms()?)?;
    let ready = fixture.registry.maintenance_plan(plan.id)?;
    fixture.registry.approve_maintenance_plan(
        plan.id,
        ready.preview_digest.context("no preview")?,
        false,
        unix_ms()?,
    )?;
    fixture.registry.advance_maintenance_plans(unix_ms()?)?;
    let job_id = fixture
        .registry
        .maintenance_plan_page(plan.id, None, 1)?
        .items[0]
        .action_job
        .context("no action job")?;
    let job = fixture.registry.job(job_id)?;
    let active = fixture.collection().join("active.json");
    fs::write(&active, b"{\"version\":")?;
    let worker = fixture.start()?;
    assert_eq!(
        fixture.settled(&job).await?.outcome,
        Some(JobOutcome::Failed {
            code: "maintenance_plan_stale".into()
        }),
    );
    drop(worker);
    assert_eq!(fs::read(active)?, b"{\"version\":");
    assert_eq!(
        fixture
            .registry
            .maintenance_plan_page(plan.id, None, 1)?
            .items[0]
            .phase,
        ItemPhase::Stale
    );
    Ok(())
}

#[tokio::test]
async fn missing_historical_storage_without_settings_can_be_rebuilt() -> Result<()> {
    let mut fixture = Fixture::new(false)?;
    drop(fixture.index(false).await?);
    let project = fixture.registration.binding;
    let expected = fixture
        .registry
        .inspection(project)?
        .context("inspection missing")?
        .snapshot
        .settings_digest;
    fs::remove_dir_all(fixture.collection())?;
    let refresh = fixture.enqueue(JobKind::Index)?;
    let rebuild = fixture.enqueue(JobKind::Rebuild)?;
    let worker = fixture.start()?;
    assert_eq!(fixture.settled(&rebuild).await?.state, JobState::Succeeded);
    assert_eq!(fixture.settled(&refresh).await?.state, JobState::Succeeded);
    drop(worker);
    let observed = fixture
        .registry
        .inspection(project)?
        .context("rebuilt inspection missing")?;
    assert_eq!(observed.snapshot.settings_digest, expected);
    fixture.check_search(false)
}

#[tokio::test]
async fn missing_historical_storage_checks_the_saved_settings_and_registry_limits_independently()
-> Result<()> {
    use airk_core::generated_files::GeneratedFilesDefault;

    for saved_limits in [false, true] {
        let mut fixture = Fixture::new(false)?;
        let worker = fixture.index(false).await?;
        let project = fixture.registration.binding;
        let original = fixture
            .registry
            .inspection(project)?
            .context("original inspection")?
            .snapshot;
        if saved_limits {
            fixture.save_limits().await?;
        }
        drop(worker);
        let active = fixture
            .collection()
            .join("incarnations")
            .join(original.incarnation.to_string());
        if saved_limits {
            // The saved limits remain in the registry even if the file is gone.
            fs::remove_file(active.join("scan-limits.json"))?;
        } else {
            fs::write(
                active.join(GeneratedFilesDefault::FILE),
                GeneratedFilesDefault::ON.bytes()?,
            )?;
        }
        let inspection = fixture.enqueue(JobKind::Inspect)?;
        let worker = fixture.start()?;
        assert_eq!(
            fixture.settled(&inspection).await?.state,
            JobState::Succeeded
        );
        drop(worker);
        let observed = fixture
            .registry
            .inspection(project)?
            .context("updated inspection")?
            .snapshot;
        assert_eq!(
            observed.settings_digest == original.settings_digest,
            saved_limits
        );
        let storage = fixture.collection();
        let old = fixture._owner.path().join("old-index");
        fs::rename(&storage, &old)?;
        let rebuild = fixture.enqueue(JobKind::Rebuild)?;
        let worker = fixture.start()?;
        assert_eq!(
            fixture.settled(&rebuild).await?.outcome,
            Some(JobOutcome::Failed {
                code: "rebuild_index_storage_missing".into()
            })
        );
        drop(worker);
        assert!(!storage.try_exists()?);
        assert!(old.is_dir());
    }
    Ok(())
}

#[tokio::test]
async fn a_waiting_folder_change_refuses_rebuild_before_selection_or_source_work() -> Result<()> {
    let mut fixture = Fixture::new(false)?;
    drop(fixture.index(false).await?);
    let binding = fixture.registration.binding;
    let request = ConfigurationRequest {
        prepare: true,
        incarnation: fixture.registry.incarnation()?,
        settings: binding,
        configuration: ProjectConfiguration::Detail {
            level: airk_core::extraction::IndexDetail::Detailed,
        },
    };
    let change = fixture.registry.enqueue_configuration(
        binding,
        new_instance_id()?,
        &fixture.key()?,
        &request,
        airk_host::runtime_pair::engine_identity()?,
    )?;
    damage_selection(&fixture, "empty manifest")?;
    let rebuild = fixture.enqueue(JobKind::Rebuild)?;
    let worker = fixture.start()?;
    assert_eq!(
        fixture.settled(&rebuild).await?.outcome,
        Some(JobOutcome::Failed {
            code: "rebuild_folder_change_unverified".into()
        }),
    );
    drop(worker);
    assert_eq!(fixture.registry.job(change.id)?.state, JobState::Pending);
    assert!(fs::read(fixture.collection().join("active.json"))?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_recovered_selection_keeps_its_settings_while_the_source_is_offline() -> Result<()> {
    use rusqlite::{Connection, OpenFlags, OptionalExtension};

    for finish in ["return", "cancel", "remove"] {
        let mut fixture = Fixture::new(true)?;
        drop(fixture.index(true).await?);
        let project = fixture.registration.binding;
        let saved = fixture
            .registry
            .inspection(project)?
            .context("inspection missing")?;
        let source = PathBuf::from(&fixture.registration.root);
        let unplugged = source.with_file_name("source-offline");
        let old = fixture
            .collection()
            .join("incarnations")
            .join(saved.snapshot.incarnation.to_string());
        damage_selection(&fixture, "missing manifest")?;
        fs::rename(&source, &unplugged)?;
        let cancel_queue = if finish == "cancel" {
            let db = Connection::open_with_flags(
                fixture.control.join("service-1.4.sqlite3"),
                OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            // Initial indexing can leave an automatic check queued before this rebuild.
            let prior_verify = db
                .query_row(
                    "SELECT j.id FROM service_background_audit a JOIN service_jobs j ON j.id=a.job
                     WHERE a.project=?1 AND a.manual=0 AND j.project=a.project
                       AND j.kind='verify' AND j.state IN ('pending','running')",
                    [project.to_string()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            Some((db, prior_verify))
        } else {
            None
        };
        let rebuild = fixture.enqueue(JobKind::Rebuild)?;
        let engine = airk_host::runtime_pair::engine_identity()?;
        let work_budget = format!("work:{project}");
        for _ in 0..3 {
            fixture
                .registry
                .recovery_failed(&work_budget, engine, unix_ms()?)?;
        }
        let worker = fixture.start()?;
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut tick = unix_ms()?.saturating_add(120_000);
        loop {
            let current = fixture.registry.job(rebuild.id)?;
            ensure!(
                !matches!(current.state, JobState::Failed | JobState::Canceled),
                "offline rebuild ended instead of waiting: {current:?}"
            );
            if fixture
                .registry
                .waiting_recoveries(tick)?
                .iter()
                .any(|wait| {
                    wait.job == rebuild.id
                        && matches!(
                            wait.condition,
                            airk_store::service::registry::RecoveryCondition::Source
                        )
                })
            {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "the offline rebuild did not record its wait"
            );
            tokio::task::yield_now().await;
        }
        for _ in 0..5 {
            assert_eq!(fixture.registry.job(rebuild.id)?.attempts, 0);
            assert_eq!(
                fixture
                    .registry
                    .recovery_budget(&work_budget, engine)?
                    .failures,
                3
            );
            assert!(
                old.is_dir(),
                "the old slot was retired while the source was away"
            );
            fixture.registry.check_recovery(rebuild.id, false, tick)?;
            tick += 30_001;
            assert!(
                fixture
                    .registry
                    .waiting_recoveries(tick)?
                    .iter()
                    .any(|wait| wait.job == rebuild.id)
            );
        }
        assert!(fixture.collection().join("active.json").is_file());
        assert_eq!(
            fixture.registry.rebuild_status_reason(project)?,
            Some(("source_unavailable".into(), true))
        );
        drop(worker);

        if finish == "cancel" {
            fixture.registry.cancel_pending(rebuild.id)?;
            fixture.registry.check_recovery(rebuild.id, false, tick)?;
            assert_eq!(fixture.registry.job(rebuild.id)?.state, JobState::Canceled);
            assert!(
                !fixture
                    .registry
                    .waiting_recoveries(tick)?
                    .iter()
                    .any(|wait| wait.job == rebuild.id)
            );
            assert_ne!(
                fixture.registry.rebuild_status_reason(project)?,
                Some(("source_unavailable".into(), true))
            );
        } else if finish == "remove" {
            fixture.remove()?;
        }
        fs::rename(unplugged, source)?;
        // Deliver the normal source-ready observation using the injected
        // time, then start a new owner over the saved job record.
        fixture.registry.check_recovery(rebuild.id, true, tick)?;
        if finish == "return" {
            let worker = fixture.start()?;
            let completed = fixture.settled(&rebuild).await?;
            assert_eq!(
                (completed.state, completed.attempts),
                (JobState::Succeeded, 1)
            );
            drop(worker);
            let after = fixture
                .registry
                .inspection(project)?
                .context("inspection missing after return")?;
            assert_eq!(
                after.snapshot.settings_digest,
                saved.snapshot.settings_digest
            );
            fixture.check_search(true)?;
        } else {
            assert_eq!(fixture.registry.job(rebuild.id)?.state, JobState::Canceled);
            if let Some((db, prior_verify)) = cancel_queue {
                let mut jobs = db.prepare(
                    "SELECT id,kind,state FROM service_jobs
                     WHERE project=?1 AND state IN ('pending','running') ORDER BY seq",
                )?;
                let unsettled = jobs
                    .query_map([project.to_string()], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                assert!(
                    unsettled.iter().all(|(id, kind, _)| {
                        prior_verify.as_deref() == Some(id.as_str()) && kind == "verify"
                    }),
                    "cancel left unexpected unsettled work: {unsettled:?}, prior Verify: {prior_verify:?}"
                );
            } else {
                assert!(!fixture.registry.has_unsettled_work(project)?);
            }
            assert!(
                !fixture
                    .registry
                    .waiting_recoveries(tick)?
                    .iter()
                    .any(|wait| wait.job == rebuild.id)
            );
            assert!(old.is_dir(), "canceling or removing deleted old storage");
        }
    }
    Ok(())
}

#[tokio::test]
async fn an_exclusion_added_after_indexing_survives_each_rebuild_damage() -> Result<()> {
    for damage in ["truncated", "missing manifest", "missing slot"] {
        let mut fixture = Fixture::with_exclusion(true, false)?;
        drop(fixture.index(true).await?);
        fixture.exclude_after_index().await?;
        let capsule =
            airk_store::current::policy_capsule::PolicyCapsule::load(&fixture.collection())?
                .context("policy capsule is missing")?;
        assert!(capsule.planned_removal.is_some() && capsule.application.is_some());
        fixture.check_search(true)?;
        damage_selection(&fixture, damage)?;
        let rebuild = fixture.enqueue(JobKind::Rebuild)?;
        let worker = fixture.start()?;
        let done = fixture.settled(&rebuild).await?;
        assert_eq!(done.state, JobState::Succeeded, "{damage}: {done:?}");
        drop(worker);
        fixture.check_search(true)?;
    }
    Ok(())
}

#[tokio::test]
async fn a_planned_or_different_saved_exclusion_never_authorizes_rebuild() -> Result<()> {
    for planned_only in [true, false] {
        let mut fixture = Fixture::with_exclusion(true, false)?;
        drop(fixture.index(true).await?);
        fixture.exclude_after_index().await?;
        let mut capsule =
            airk_store::current::policy_capsule::PolicyCapsule::load(&fixture.collection())?
                .context("policy capsule is missing")?;
        assert!(capsule.planned_removal.is_some());
        if planned_only {
            capsule.application = None;
        } else {
            assert_eq!(capsule.policy.denies.len(), 1);
            capsule.policy.denies.clear();
            capsule.application.as_mut().unwrap().policy_digest = capsule.policy.identity()?;
        }
        // Emulate a stopped or inconsistent on-disk policy. The normal
        // writer refuses to change a completed capsule in place.
        fs::write(
            fixture.collection().join("source-policy.json"),
            serde_json::to_vec(&capsule)?,
        )?;
        damage_selection(&fixture, "truncated")?;
        let active = fixture.collection().join("active.json");
        let before = fs::read(&active)?;
        let rebuild = fixture.enqueue(JobKind::Rebuild)?;
        let worker = fixture.start()?;
        assert_eq!(
            fixture.settled(&rebuild).await?.outcome,
            Some(JobOutcome::Failed {
                code: "rebuild_exclusions_unverified".into()
            })
        );
        drop(worker);
        assert_eq!(fs::read(active)?, before);
    }
    Ok(())
}

#[tokio::test]
async fn a_waiting_fenced_change_only_blocks_its_own_rebuild() -> Result<()> {
    for own_folder in [true, false] {
        let mut fixture = Fixture::new(false)?;
        drop(fixture.index(false).await?);
        let project = fixture.registration.binding;
        let backing = if own_folder {
            project
        } else {
            let source = fixture._owner.path().join("other-source");
            let data = fixture._owner.path().join("other-data");
            fs::create_dir(&source)?;
            fs::create_dir(&data)?;
            let other = airk_kernel::service_projects::registration(&source, &data, "other")?;
            airk_host::catalog_test_fixture::reviewed_folder(
                &mut fixture.registry,
                &other,
                vec![SetupSource {
                    owner: true,
                    canonical_path: other.root.clone(),
                    aliases: Vec::new(),
                }],
                79,
            )?;
            other.binding
        };
        let index = fixture
            .registry
            .catalog_index_for_binding(backing)?
            .context("folder missing")?;
        let request = CatalogRequest {
            caller: new_instance_id()?,
            key: fixture.key()?,
            expected_catalog_revision: fixture
                .registry
                .catalog_state()?
                .context("catalog missing")?
                .revision,
            operation: CatalogOperation::RetireIndex {
                id: index.id,
                expected_definition_revision: index.definition_revision,
                expected_source_revision: index.source_revision,
                reason: IndexRetirementReason::Explicit,
            },
        };
        let preview = fixture.registry.catalog_preview(&request)?.identity()?;
        damage_selection(&fixture, "empty manifest")?;
        let rebuild = fixture.enqueue(JobKind::Rebuild)?;
        fixture.prepare_folder_change(&request, preview, index.id, backing)?;
        let worker = fixture.start()?;
        let done = fixture.settled(&rebuild).await?;
        drop(worker);
        if own_folder {
            assert_eq!(
                done.outcome,
                Some(JobOutcome::Failed {
                    code: "rebuild_folder_change_unverified".into()
                })
            );
            assert!(fs::read(fixture.collection().join("active.json"))?.is_empty());
        } else {
            assert_eq!(done.state, JobState::Succeeded, "{done:?}");
            fixture.check_search(false)?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn the_worker_uses_the_other_settings_proof_when_one_copy_is_unreadable() -> Result<()> {
    for damage_to in ["registry", "settings file"] {
        let mut fixture = Fixture::new(true)?;
        drop(fixture.index(true).await?);
        let project = fixture.registration.binding;
        let saved = fixture
            .registry
            .inspection(project)?
            .context("inspection missing")?;
        if damage_to == "registry" {
            let limits = fixture
                .registry
                .latest_configuration(project)?
                .context("limits missing")?;
            let db = rusqlite::Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
            assert_eq!(
                db.execute(
                    "UPDATE service_configuration SET result=zeroblob(length(result)) WHERE job=?1",
                    [limits.id.to_string()]
                )?,
                1
            );
        } else {
            let old_roots = fixture
                .collection()
                .join("incarnations")
                .join(saved.snapshot.incarnation.to_string())
                .join("roots.json");
            fs::write(old_roots, b"{")?;
        }
        damage_selection(&fixture, "truncated")?;
        let rebuild = fixture.enqueue(JobKind::Rebuild)?;
        let worker = fixture.start()?;
        let done = fixture.settled(&rebuild).await?;
        drop(worker);
        assert_eq!(done.state, JobState::Succeeded, "{damage_to}: {done:?}");
        let rebuilt = fixture
            .registry
            .inspection(project)?
            .context("rebuilt inspection missing")?;
        assert_eq!(
            rebuilt.snapshot.settings_digest,
            saved.snapshot.settings_digest
        );
        fixture.check_search(true)?;
    }
    Ok(())
}

#[tokio::test]
async fn stopping_after_the_empty_storage_owner_never_mints_other_settings() -> Result<()> {
    for historical in [true, false] {
        let mut fixture = Fixture::with_exclusion(!historical, false)?;
        drop(fixture.index(false).await?);
        let project = fixture.registration.binding;
        let expected = fixture
            .registry
            .inspection(project)?
            .context("inspection missing")?
            .snapshot
            .settings_digest;
        let directory = fixture.collection();
        let owner = fs::read(directory.join("service-owner.json"))?;
        fs::remove_dir_all(&directory)?;
        fs::create_dir(&directory)?;
        fs::write(directory.join("manifest.lock"), [])?;
        fs::write(directory.join("service-owner.json"), &owner)?;
        let rebuild = fixture.enqueue(JobKind::Rebuild)?;
        let worker = fixture.start()?;
        let finished = fixture.settled(&rebuild).await?;
        drop(worker);
        assert_eq!(fs::read(directory.join("service-owner.json"))?, owner);
        if historical {
            assert_eq!(finished.state, JobState::Succeeded);
            let rebuilt = fixture
                .registry
                .inspection(project)?
                .context("rebuilt inspection missing")?;
            assert_eq!(rebuilt.snapshot.settings_digest, expected);
            fixture.check_search(false)?;
        } else {
            assert_eq!(
                finished.outcome,
                Some(JobOutcome::Failed {
                    code: "rebuild_index_storage_missing".into()
                })
            );
            assert!(!directory.join("active.json").exists());
        }
    }
    Ok(())
}

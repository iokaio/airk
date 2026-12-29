// SPDX-License-Identifier: Apache-2.0
//! A registered folder over a size limit, with the real owner of the registry,
//! the real supervisor and a real worker. Nobody asks for anything.
use super::*;
use crate::service_management::{CatalogBinding, Management};
use airk_catalog_control::catalog_admission::NativeCatalogAdmission;
use airk_core::{
    catalog_policy::PolicySnapshot,
    catalog_source_draft::{
        SourceMutationDraft, SourceMutationDraftSelection, SourceMutationSelection,
    },
    identity::{Incarnation, Sha256Digest},
    index_catalog::{IndexId, PathScope, ScopeAtom, SourceRootId},
    service::{ControlMethod, ControlResponse, JobKind, JobOutcome, JobRecord},
    size_exclusions::{SizeCheck, SizeExclusion, SizeLimit},
    source_policy::DenyReason,
};
use airk_kernel::{
    Kernel,
    limits::ScanLimits,
    service_broker::{Broker, BrokerLimits},
};
use airk_store::service::{ServiceLease, registry::catalog::look::eyes_here};
use std::{path::PathBuf, sync::Mutex};

const INSTANCE: Incarnation = Incarnation::from_bytes([31; 16]);

/// Keeps what the worker measured until the test hands it on.
#[derive(Default)]
struct Held(Mutex<Vec<(ProjectBinding, Box<OversizedIndex>)>>);
impl airk_supervisor::project_supervisor::OversizedIndexReporter for Held {
    fn try_report(
        &self,
        project: ProjectBinding,
        measured: Box<OversizedIndex>,
    ) -> std::result::Result<(), Box<OversizedIndex>> {
        self.0.lock().unwrap().push((project, measured));
        Ok(())
    }
}

type Hook = Box<dyn FnOnce() + Send>;
static BEFORE_APPLY: Mutex<Vec<(ProjectBinding, Hook)>> = Mutex::new(Vec::new());

/// The owner of the registry has reviewed the exclusions of `project` and is
/// about to apply them.
pub(super) fn before_apply(project: ProjectBinding) {
    let hook = {
        let mut hooks = BEFORE_APPLY.lock().unwrap();
        let at = hooks.iter().position(|(wanted, _)| *wanted == project);
        at.map(|at| hooks.remove(at).1)
    };
    if let Some(hook) = hook {
        hook();
    }
}

struct Service {
    management: Management,
    gate: NativeCatalogAdmission,
    held: Arc<Held>,
    nonces: AtomicUsize,
    _supervisor: airk_supervisor::project_supervisor::Supervisor,
    _sources: airk_supervisor::source_supervisor::SourceSupervisor,
    root: PathBuf,
    folder: PathBuf,
    index: IndexId,
    project: ProjectBinding,
    owner: tempfile::TempDir,
}

/// Start a service with one new folder that holds `files` and may index no more
/// than `limits`. With `hold`, what a worker measures waits for the test.
fn start(files: &[(&str, usize)], limits: ScanLimits, hold: bool) -> Result<Service> {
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
    let data = base.join("folder-40-data");
    std::fs::create_dir(&data)?;
    airk_store::service::data_scope::bind(&data, &root, registry.incarnation()?)?;
    let index = airk_host::catalog_test_fixture::empty_folder(&mut registry, &base, 40)?.index_id;
    let project = registry.bindings()?[0];
    let folder = base.join("folder-40");
    for (path, bytes) in files {
        write(&folder, path, *bytes)?;
    }
    Kernel::open_service_collection(&folder, Some(data), "folder-40")?
        .configure_scan_limits(limits)?;

    drop(registry);
    serve(
        Place {
            root,
            folder,
            index,
            project,
            owner,
        },
        lease,
        INSTANCE,
        hold,
    )
}

/// Where the fixture lives. It stays when the service stops.
struct Place {
    root: PathBuf,
    folder: PathBuf,
    index: IndexId,
    project: ProjectBinding,
    owner: tempfile::TempDir,
}

/// Run a service over a prepared fixture.
fn serve(
    place: Place,
    lease: Arc<ServiceLease>,
    instance: Incarnation,
    hold: bool,
) -> Result<Service> {
    let root = place.root.clone();
    let mut registry = ServiceRegistry::open_for_service(&lease, instance)?;
    registry.record_service_instance(&lease, instance)?;
    let catalog = registry.catalog_state()?.context("active catalog")?;
    let gate = NativeCatalogAdmission::new(instance, catalog.namespace, catalog.revision, 1)?;
    let (log, _) = airk_host::service_logs::Log::start(root.clone(), instance);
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
    let management = Management::start_with_catalog(
        root.clone(),
        instance,
        sources.wake_handle(),
        log,
        lease,
        Some(CatalogBinding {
            gate: gate.clone(),
            control,
            registry,
            eyes: eyes_here(),
            on_missing_retired: None,
        }),
        None,
    )?;
    let held = Arc::new(Held::default());
    supervisor.set_oversized_reporter(if hold {
        held.clone()
    } else {
        management.oversized_reporter()
    })?;
    Ok(Service {
        management,
        gate,
        held,
        nonces: AtomicUsize::new(100),
        _supervisor: supervisor,
        _sources: sources,
        root,
        folder: place.folder,
        index: place.index,
        project: place.project,
        owner: place.owner,
    })
}

fn write(folder: &Path, path: &str, bytes: usize) -> Result<()> {
    let path = folder.join(path);
    std::fs::create_dir_all(path.parent().context("fixture parent")?)?;
    std::fs::write(path, "x".repeat(bytes))?;
    Ok(())
}

impl Service {
    fn saved(&self) -> Result<ServiceRegistry> {
        ServiceRegistry::open_saved(&self.root)
    }

    fn policy(&self) -> Result<Option<PolicySnapshot>> {
        self.saved()?.catalog_policy_status(self.index)
    }

    fn rules(&self) -> Result<Vec<(String, DenyReason)>> {
        let policy = self.policy()?.map(|snapshot| snapshot.policy.denies);
        let rules = policy.unwrap_or_default().into_iter();
        Ok(rules.map(|rule| (rule.path, rule.reason)).collect())
    }

    /// The files that searches and reads find.
    fn files(&self) -> Result<Vec<String>> {
        let data = self.folder.with_file_name("folder-40-data");
        let kernel = Kernel::open_service_collection(&self.folder, Some(data), "folder-40")?;
        Ok(kernel.list_files("", 100, 65_536)?.paths)
    }

    fn key(&self) -> Result<RequestKey> {
        let (namespace, epoch) = self.saved()?.saved_request_epoch()?;
        let nonce = self.nonces.fetch_add(1, Ordering::Relaxed) as u8;
        Ok(RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        })
    }

    async fn ask(&self, method: ControlMethod) -> Result<ControlResponse> {
        match self.management.request(method).await {
            ControlResponse::Failure { code } => anyhow::bail!("{code}"),
            response => Ok(response),
        }
    }

    /// Stop the service, change its registry and start it again.
    async fn restart(
        self,
        instance: Incarnation,
        between: impl FnOnce(&rusqlite::Connection) -> Result<()>,
    ) -> Result<Self> {
        let Self {
            management,
            _supervisor,
            _sources,
            root,
            folder,
            index,
            project,
            owner,
            ..
        } = self;
        drop((management, _supervisor, _sources));
        let deadline = Instant::now() + Duration::from_secs(120);
        let lease = loop {
            match ServiceLease::acquire(&root) {
                Ok(lease) => break Arc::new(lease),
                Err(error) if Instant::now() >= deadline => return Err(error),
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        };
        let registry = rusqlite::Connection::open(root.join("service-1.4.sqlite3"))?;
        between(&registry)?;
        let place = Place {
            root,
            folder,
            index,
            project,
            owner,
        };
        let service = serve(place, lease, instance, false)?;
        // The last connection to close would remove the log that a start needs.
        drop(registry);
        Ok(service)
    }

    /// Whether folders can be read. Every read of every folder asks this first.
    fn reads(&self) -> bool {
        (self.gate.catalog_clock()).is_some_and(|clock| {
            self.gate
                .begin_issue(clock.namespace, clock.revision)
                .is_ok()
        })
    }

    /// Stop the service, as if its worker had been gone after the index stored
    /// the scan of `job` and before the registry settled that job. Then start it
    /// again and wait until the job is settled.
    async fn crash_after_the_scan_of(self, job: &JobRecord) -> Result<Self> {
        let undo = |registry: &rusqlite::Connection| {
            let undone = registry.execute(
                "UPDATE service_jobs SET state='running',outcome=NULL WHERE id=?1 AND state='succeeded'",
                [job.id.to_string()],
            )?;
            let reopened = registry.execute(
                "UPDATE index_source_policies SET payload=CAST(json_set(CAST(payload AS TEXT),'$.size_adjustment_open',json('true')) AS BLOB)",
                [],
            )?;
            assert_eq!((undone, reopened), (1, 1));
            Ok(())
        };
        let service = (self.restart(Incarnation::from_bytes([32; 16]), undo)).await?;
        let settled = service
            .until("the interrupted job was not settled", |service| {
                let now = service.saved()?.job(job.id)?;
                Ok(now.outcome.is_some().then_some(now))
            })
            .await?;
        assert_eq!(settled.outcome, job.outcome);
        assert_eq!(settled.attempts, job.attempts, "the job did not run again");
        Ok(service)
    }

    async fn pause(&self, paused: bool) -> Result<()> {
        let project = self.project;
        self.ask(ControlMethod::Pause { project, paused }).await?;
        Ok(())
    }

    async fn refresh(&self) -> Result<()> {
        self.enqueue(JobKind::Reconcile).await?;
        Ok(())
    }

    async fn enqueue(&self, kind: JobKind) -> Result<JobRecord> {
        let method = ControlMethod::Enqueue {
            project: self.project,
            caller: INSTANCE,
            key: self.key()?,
            kind,
        };
        match self.ask(method).await? {
            ControlResponse::Job { job } => Ok(job),
            _ => anyhow::bail!("not a job"),
        }
    }

    /// What the worker measured after the first scan failed.
    async fn measured(&self) -> Result<Box<OversizedIndex>> {
        let (_, measured) = self
            .until("nothing was measured", |service| {
                Ok(service.held.0.lock().unwrap().pop())
            })
            .await?;
        Ok(measured)
    }

    fn source_root(&self) -> Result<SourceRootId> {
        Ok(self.saved()?.catalog_index_sources(self.project)?[0].source_root_id)
    }

    async fn draft(&self, change: SourceMutationSelection) -> Result<SourceMutationDraft> {
        let revision = (self.saved()?.catalog_state()?.context("catalog")?).revision;
        let selection = SourceMutationDraftSelection {
            key: self.key()?,
            expected_catalog_revision: revision,
            index_id: self.index,
            change,
        };
        match self
            .ask(ControlMethod::CatalogSourceMutationDraft { selection })
            .await?
        {
            ControlResponse::CatalogSourceMutationDraft { draft, .. } => Ok(draft),
            _ => anyhow::bail!("no draft"),
        }
    }

    /// Review and apply one change of the user.
    async fn change(&self, change: SourceMutationSelection) -> Result<()> {
        let draft = self.draft(change).await?;
        self.ask(ControlMethod::CatalogApply {
            request: draft.request,
            preview_digest: draft.preview_digest,
        })
        .await?;
        Ok(())
    }

    fn hand_on(&self, measured: Box<OversizedIndex>) {
        let reporter = self.management.oversized_reporter();
        assert!(reporter.try_report(self.project, measured).is_ok());
    }

    fn last_scan(&self) -> Result<Option<JobRecord>> {
        let registry = self.saved()?;
        let attempt =
            registry.source_freshness(self.project, super::super::unix_ms_now()?, None)?;
        attempt
            .attempt
            .and_then(|attempt| attempt.job)
            .map(|job| registry.job(job))
            .transpose()
    }

    /// Wait until `ready` answers. The service works by itself meanwhile.
    async fn until<T>(&self, what: &str, ready: impl Fn(&Self) -> Result<Option<T>>) -> Result<T> {
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            // The registry can be busy for a moment.
            if let Ok(Some(value)) = ready(self) {
                return Ok(value);
            }
            if Instant::now() >= deadline {
                anyhow::bail!(
                    "{what}: last scan {:?}, policy {:?}",
                    self.last_scan()?.map(|job| job.outcome),
                    self.policy()?
                );
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Wait until the exclusions are in effect.
    async fn applied(&self) -> Result<PolicySnapshot> {
        self.until("not left out", |service| {
            let policy = service.policy()?;
            Ok(policy.filter(|policy| policy.application.is_some()))
        })
        .await
    }

    /// The next scan after `last` that ended like `ended`.
    async fn scan(
        &self,
        what: &str,
        last: Option<Sha256Digest>,
        ended: impl Fn(&JobOutcome) -> bool,
    ) -> Result<JobRecord> {
        self.until(what, |service| {
            Ok(service
                .last_scan()?
                .filter(|job| Some(job.id) != last && job.outcome.as_ref().is_some_and(&ended)))
        })
        .await
    }

    async fn failed(&self, last: Option<Sha256Digest>, cause: &str) -> Result<JobRecord> {
        self.scan(
            cause,
            last,
            |outcome| matches!(outcome, JobOutcome::Failed { code } if code.ends_with(cause)),
        )
        .await
    }

    async fn indexed(&self, last: Option<Sha256Digest>) -> Result<JobRecord> {
        let done = |outcome: &JobOutcome| matches!(outcome, JobOutcome::Succeeded { .. });
        self.scan("no scan completed", last, done).await
    }
}

fn at_most(corpus_bytes: usize) -> ScanLimits {
    ScanLimits {
        corpus_bytes,
        ..ScanLimits::default()
    }
}

const OVER_SOURCE: &str = "source_byte_limit_exceeded";

/// The first pass of a new folder fails, AIRK leaves out the one folder that is
/// enough, and the next pass completes the index.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_folder_over_the_limit_ends_with_a_complete_index_by_itself() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), false)?;
    let done = service.indexed(None).await?;
    let policy = service.policy()?.context("no exclusions")?;
    let [rule] = policy.policy.denies.as_slice() else {
        anyhow::bail!("{:?}", policy.policy.denies);
    };
    assert_eq!(rule.path, "old");
    let size = SizeExclusion {
        limit: SizeLimit::SourceBytes,
        allowed: 500,
        measured: 750,
        source_bytes: 300,
        files: 1,
        extracted_bytes: None,
    };
    assert_eq!(rule.size, Some(size));
    assert!(!policy.size_adjustment_open, "the complete scan ends it");
    assert_eq!(service.files()?, ["keep/a.txt", "runs/a.txt"]);

    // The folder grows after a complete scan, so AIRK may adjust it once more.
    // What it left out before stays out.
    write(&service.folder, "late/a.txt", 200)?;
    service.refresh().await?;
    service.indexed(Some(done.id)).await?;
    assert_eq!(
        service.rules()?,
        [
            ("old".into(), DenyReason::Size),
            ("late".into(), DenyReason::Size)
        ]
    );
    assert_eq!(service.files()?, ["keep/a.txt", "runs/a.txt"]);
    Ok(())
}

/// An index of an earlier version keeps its generated files until it is over a
/// limit. Then AIRK first leaves these out, and no folder if that is enough.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_index_over_the_limit_first_loses_its_generated_files() -> Result<()> {
    let logs = (0..60)
        .map(|at| format!("runs/log/call-20260303T1015{at:02}.{at:03}.json"))
        .collect::<Vec<_>>();
    let mut files = vec![("keep/a.txt", 100), ("old/a.txt", 300)];
    files.extend(logs.iter().map(|path| (&**path, 10)));
    let service = start(&files, at_most(500), false)?;
    service.indexed(None).await?;
    let policy = service.policy()?.context("policy")?.policy;
    assert_eq!(
        serde_json::to_value(&policy.generated_files)?,
        serde_json::json!({"rule": 1, "on": true, "kept": []})
    );
    assert_eq!(policy.denies, []);
    assert_eq!(service.files()?, ["keep/a.txt", "old/a.txt"]);
    Ok(())
}

/// The folder grows again before a scan completes. AIRK left folders out once
/// for this failure, so it reports the next one and changes nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_failure_after_one_adjustment_is_reported_and_changes_nothing() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), true)?;
    let measured = service.measured().await?;
    let first = service.failed(None, OVER_SOURCE).await?;
    assert_eq!(measured.job, first.id);
    // A paused folder still applies the exclusion, and its refresh waits.
    service.pause(true).await?;
    service.hand_on(measured);
    service.applied().await?;
    write(&service.folder, "late/a.txt", 200)?;
    service.pause(false).await?;
    let second = service.failed(Some(first.id), OVER_SOURCE).await?;
    assert_eq!(service.rules()?, [("old".into(), DenyReason::Size)]);
    assert!(service.policy()?.context("policy")?.size_adjustment_open);
    // What the second failure would have measured arrives before the next scan.
    std::fs::remove_file(service.folder.join("late/a.txt"))?;
    service.refresh().await?;
    service.indexed(Some(second.id)).await?;
    assert_eq!(service.held.0.lock().unwrap().len(), 0, "measured again");
    Ok(())
}

/// The worker is gone after the index stored the complete scan and before the
/// registry settled its job. The next worker settles the job, and with it the
/// marker, so AIRK may adjust the folder again when it grows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refresh_settled_after_a_crash_allows_the_next_adjustment() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), false)?;
    let done = service.indexed(None).await?;
    let service = service.crash_after_the_scan_of(&done).await?;
    let policy = service.policy()?.context("policy")?;
    assert!(!policy.size_adjustment_open, "the stored scan ends it");

    write(&service.folder, "late/a.txt", 200)?;
    service.refresh().await?;
    service.indexed(Some(done.id)).await?;
    assert_eq!(
        service.rules()?,
        [
            ("old".into(), DenyReason::Size),
            ("late".into(), DenyReason::Size)
        ]
    );
    Ok(())
}

/// The same for a rebuild, which its own receipt settles.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rebuild_settled_after_a_crash_ends_the_adjustment() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), false)?;
    service.indexed(None).await?;
    let rebuild = service.enqueue(JobKind::Rebuild).await?;
    let rebuild = service
        .until("the rebuild did not finish", |service| {
            let now = service.saved()?.job(rebuild.id)?;
            Ok(now.outcome.is_some().then_some(now))
        })
        .await?;
    assert!(matches!(
        rebuild.outcome,
        Some(JobOutcome::Succeeded { .. })
    ));
    let service = service.crash_after_the_scan_of(&rebuild).await?;
    let policy = service.policy()?.context("policy")?;
    assert!(!policy.size_adjustment_open, "the stored scan ends it");
    Ok(())
}

/// Nothing below the source folder is enough, so AIRK leaves nothing out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_folder_that_no_choice_helps_stays_as_it_is() -> Result<()> {
    let service = start(&[("all.txt", 700), ("old/a.txt", 300)], at_most(500), true)?;
    service.failed(None, OVER_SOURCE).await?;
    // The folder shrinks. The failed scan left nothing behind that would keep
    // the next one from completing.
    std::fs::remove_file(service.folder.join("all.txt"))?;
    service.refresh().await?;
    service.indexed(None).await?;
    assert!(service.held.0.lock().unwrap().is_empty());
    assert!(service.policy()?.is_none());
    assert_eq!(service.files()?, ["old/a.txt"]);
    Ok(())
}

/// Another connection holds the registry when AIRK leaves the folder out. Reads
/// go on meanwhile, and the exclusion follows once the registry is free.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_registry_delays_the_adjustment_and_closes_no_read() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), true)?;
    let measured = service.measured().await?;
    service.failed(None, OVER_SOURCE).await?;
    let other = rusqlite::Connection::open(service.root.join("service-1.4.sqlite3"))?;
    let clock = service.gate.catalog_clock().context("clock")?;
    let before = service.gate.begin_issue(clock.namespace, clock.revision)?;
    let (hold, held) = std::sync::mpsc::channel();
    let hook = move || {
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        hold.send(other).unwrap();
    };
    (BEFORE_APPLY.lock().unwrap()).push((service.project, Box::new(hook)));
    service.hand_on(measured);
    // The attempt has closed the admission, so it is about to write.
    service
        .until("the adjustment did not begin", |service| {
            Ok((service.gate.check_issue(before).is_err()).then_some(()))
        })
        .await?;
    // The registry is still busy.
    service
        .until("no folder can be read", |service| {
            Ok(service.reads().then_some(()))
        })
        .await?;
    assert_eq!(service.rules()?, []);
    let other = held.recv()?;
    other.execute_batch("ROLLBACK")?;
    service.applied().await?;
    service.refresh().await?;
    service.indexed(None).await?;
    assert_eq!(service.rules()?, [("old".into(), DenyReason::Size)]);
    assert!(service.reads());
    Ok(())
}

/// The service ends after a folder was measured and before it was adjusted. The
/// next one finds that and makes the adjustment, without a request.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_adjustment_that_an_ended_service_owes_is_made_after_the_start() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), true)?;
    service.measured().await?;
    let failed = service.failed(None, OVER_SOURCE).await?;
    let service = service
        .restart(Incarnation::from_bytes([32; 16]), |_| Ok(()))
        .await?;
    service.indexed(Some(failed.id)).await?;
    assert_eq!(service.rules()?, [("old".into(), DenyReason::Size)]);
    assert_eq!(service.files()?, ["keep/a.txt", "runs/a.txt"]);
    Ok(())
}

/// The same for a watched folder. Its changes are not indexed, and the next scan
/// for them is put off for hours, so the folder does not count as settled.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watched_folder_whose_next_scan_is_put_off_is_adjusted_after_the_start() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), true)?;
    let failed = service.failed(None, OVER_SOURCE).await?;
    let project = service.project;
    let enabled = true;
    service
        .ask(ControlMethod::ConfigureWatch { project, enabled })
        .await?;
    let now_ms = super::super::unix_ms_now()?;
    service
        .until("the next scan is not put off", |service| {
            let registry = service.saved()?;
            let watch = registry.watch(project)?.observation;
            let later = registry.source_backoff(project)?;
            let later = later.is_some_and(|(_, next_ms)| next_ms > now_ms + 1_800_000);
            let waits = watch.requested_revision > watch.completed_revision;
            Ok(
                (later && waits && registry.pending_job_observation(project)?.is_none())
                    .then_some(()),
            )
        })
        .await?;
    let service = service
        .restart(Incarnation::from_bytes([32; 16]), |_| Ok(()))
        .await?;
    service.indexed(Some(failed.id)).await?;
    assert_eq!(service.rules()?, [("old".into(), DenyReason::Size)]);
    Ok(())
}

/// The user excludes a folder while the measurement is under way. That change
/// stays, and AIRK adds nothing to it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_by_the_user_wins_over_a_measurement_before_it() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), true)?;
    let measured = service.measured().await?;
    service.failed(None, OVER_SOURCE).await?;
    let source_root_id = service.source_root()?;
    service
        .change(SourceMutationSelection::TrimPath {
            source_root_id,
            kind: PathScope::Subtree,
            path: "runs".into(),
        })
        .await?;
    service.hand_on(measured);
    service.applied().await?;
    service.refresh().await?;
    service.indexed(None).await?;
    assert_eq!(service.rules()?, [("runs".into(), DenyReason::Trim)]);
    assert_eq!(service.files()?, ["keep/a.txt", "old/a.txt"]);
    Ok(())
}

/// One change of the user takes back what AIRK left out, leaves out a file
/// instead and refreshes the index. The folder then fits, so nothing that AIRK
/// chose comes back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replacement_refreshes_by_itself_and_what_it_took_back_stays_in() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), false)?;
    let first = service.indexed(None).await?;
    let rule = service.policy()?.context("policy")?.policy.denies[0].rule_id;
    let file = ScopeAtom {
        source_root_id: service.source_root()?,
        kind: PathScope::Exact,
        path: "runs/a.txt".into(),
    };
    let replacement = SourceMutationSelection::ReplaceSizeExclusions {
        removed: vec![rule],
        added: vec![file],
    };
    // The registry checks the review before anything is measured. The caller
    // measures, so that no change waits for it.
    let draft = service.draft(replacement).await?;
    let measure = |preview_digest| ControlMethod::CatalogPolicyMeasure {
        request: draft.request.clone(),
        preview_digest,
    };
    let answer = service.ask(measure(draft.preview_digest)).await?;
    let ControlResponse::CatalogPolicyMeasured {
        request_digest,
        size_check,
        generated_files: None,
    } = answer
    else {
        anyhow::bail!("not measured");
    };
    assert_eq!(request_digest, draft.preview.request_digest);
    assert_eq!(size_check, SizeCheck::Unavailable {});
    let other = service
        .ask(measure(Sha256Digest::from_bytes([9; 32])))
        .await;
    assert!(other.is_err(), "another review is not measured");
    assert_eq!(service.rules()?, [("old".into(), DenyReason::Size)]);

    service
        .ask(ControlMethod::CatalogApply {
            request: draft.request.clone(),
            preview_digest: draft.preview_digest,
        })
        .await?;
    // Nobody asks for a refresh.
    let second = service.indexed(Some(first.id)).await?;
    assert_eq!(service.rules()?, [("runs/a.txt".into(), DenyReason::Trim)]);
    assert_eq!(service.files()?, ["keep/a.txt", "old/a.txt"]);
    service.refresh().await?;
    service.indexed(Some(second.id)).await?;
    assert_eq!(service.rules()?, [("runs/a.txt".into(), DenyReason::Trim)]);
    Ok(())
}

/// The user leaves out several folders instead. The reply of the review names the
/// one that AIRK cannot follow, outside of what the user approves, and the change
/// is applied as it was reviewed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replacement_by_several_folders_names_what_airk_cannot_follow() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), false)?;
    let first = service.indexed(None).await?;
    let rule = service.policy()?.context("policy")?.policy.denies[0].rule_id;
    let source_root_id = service.source_root()?;
    let folder = |path: &str| ScopeAtom {
        source_root_id,
        kind: PathScope::Subtree,
        path: path.into(),
    };
    let source = service.folder.to_str().context("path")?;
    let reviews = service.gate.reviewed_folders();
    reviews.put_elsewhere(source, "runs");
    let revision = (service.saved()?.catalog_state()?.context("catalog")?).revision;
    let selection = SourceMutationDraftSelection {
        key: service.key()?,
        expected_catalog_revision: revision,
        index_id: service.index,
        change: SourceMutationSelection::ReplaceSizeExclusions {
            removed: vec![rule],
            added: vec![folder("runs"), folder("later")],
        },
    };
    let review = ControlMethod::CatalogSourceMutationDraft { selection };
    let reply = serde_json::to_value(service.ask(review.clone()).await?)?;
    assert_eq!(serde_json::to_value(service.ask(review).await?)?, reply);
    assert_eq!(
        reply["untracked_folders"],
        serde_json::json!([{"index_id": service.index, "source_root_id": source_root_id, "path": "runs"}]),
        "{reply}"
    );
    assert!(reply.get("folder_tracking").is_none(), "{reply}");
    let draft = reply["draft"].to_string();
    assert!(!draft.contains("untracked"), "{draft}");
    let draft: SourceMutationDraft = serde_json::from_str(&draft)?;
    draft.validate()?;
    service
        .ask(ControlMethod::CatalogApply {
            request: draft.request,
            preview_digest: draft.preview_digest,
        })
        .await?;
    // Nobody asks for a refresh.
    service.indexed(Some(first.id)).await?;
    let mut rules = service.rules()?;
    rules.sort_by(|a, b| a.0.cmp(&b.0));
    let trimmed = ["later", "runs"].map(|path| (path.to_owned(), DenyReason::Trim));
    assert_eq!(rules, trimmed);
    assert_eq!(service.files()?, ["keep/a.txt", "old/a.txt"]);
    let status = ControlMethod::CatalogPolicyStatus {
        index_id: service.index,
    };
    let status = serde_json::to_string(&service.ask(status).await?)?;
    assert!(!status.contains("untracked"), "{status}");
    Ok(())
}

/// The user only takes the exclusion back, and the folder is still too large.
/// The next scan fails, and AIRK leaves the folder out again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exclusion_that_is_only_taken_back_returns_after_the_next_failure() -> Result<()> {
    let files = [("keep/a.txt", 100), ("old/a.txt", 300), ("runs/a.txt", 350)];
    let service = start(&files, at_most(500), false)?;
    let first = service.indexed(None).await?;
    let rule_id = service.policy()?.context("policy")?.policy.denies[0].rule_id;
    service
        .change(SourceMutationSelection::UnblockPath { rule_id })
        .await?;
    // The answer can come before the worker has stopped for the change.
    service
        .until("not taken back", |service| {
            let policy = service.policy()?.context("policy")?;
            let done = policy.application.is_some() && policy.policy.denies.is_empty();
            Ok(done.then_some(()))
        })
        .await?;
    service.refresh().await?;
    service.indexed(Some(first.id)).await?;
    assert_eq!(service.rules()?, [("old".into(), DenyReason::Size)]);
    let returned = service.policy()?.context("policy")?.policy.denies[0].rule_id;
    assert_ne!(returned, rule_id);
    assert_eq!(service.files()?, ["keep/a.txt", "runs/a.txt"]);
    Ok(())
}

#[test]
fn an_attempt_waits_for_accepted_work_and_gives_up_on_a_lasting_error() {
    let start = Instant::now();
    let project = ProjectBinding::from_bytes([1; 32]);
    let measured = Box::new(OversizedIndex {
        job: Sha256Digest::from_bytes([1; 32]),
        source_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
        policy: None,
        generated_files: false,
        folders: vec![],
    });
    let mut work = OversizedWork::new(project, measured, start);
    let busy = || -> Result<()> {
        Err(SourceChangeBusy {
            index_id: IndexId::from_identity(INSTANCE),
            pending_jobs: 1,
            running_jobs: 0,
            jobs: vec![],
            jobs_truncated: false,
            automatic_check_stop_timed_out: false,
        }
        .into())
    };
    let broken = || -> Result<()> { Err(anyhow::anyhow!("no catalog")) };
    let after = |seconds| start + Duration::from_secs(seconds);
    assert_eq!(work.judge(&broken(), after(1)), Attempt::Wait(after(2)));
    // Two hours behind a job of the user, and then a short disturbance.
    assert_eq!(work.judge(&busy(), after(7200)), Attempt::Wait(after(7201)));
    assert_eq!(
        work.judge(&broken(), after(7201)),
        Attempt::Wait(after(7202))
    );
    assert_eq!(work.judge(&broken(), after(7800)), Attempt::GivenUp);
    let obsolete = Err(MeasurementObsolete::NewerScan.into());
    assert_eq!(work.judge(&obsolete, after(3)), Attempt::Obsolete);
    assert_eq!(work.judge(&Ok(()), after(3)), Attempt::LeftOut);
}

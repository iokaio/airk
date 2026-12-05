// SPDX-License-Identifier: Apache-2.0
//! Owned native-service fixtures. Raw owner/admin fixtures exercise component
//! transports; reviewed fixtures use a real private managed installation and
//! canonical catalog setup. Neither qualifies release signatures or predecessors.
#![allow(dead_code)]
pub mod ctl;
pub mod http;
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub mod i4_fixture;
pub mod parity;
pub mod pipe;
pub mod read_retry;
mod reviewed;
use airk_core::service::{
    ControlMethod as Method, ControlResponse as Response, JobKind, JobOutcome, JobRecord,
    ProjectRegistration, RequestKey,
};
use anyhow::Context;
pub use reviewed::ReviewedScope;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};

pub(crate) type FixtureForeground = reviewed::FixtureForeground;
type Scope = (PathBuf, PathBuf, String);
static FIXTURES: OnceLock<Mutex<HashMap<Scope, Weak<Service>>>> = OnceLock::new();

/// Independently reviewed ordinary unified catalog, including canonical Answer.
/// Keep this literal roster separate from producer definitions: exact sorted
/// list equality rejects missing, extra and duplicate names on real transports.
pub(crate) fn assert_unified_mcp_catalog_names(tools: &[serde_json::Value]) {
    let expected = [
        "capabilities",
        "code_facts",
        "covering_tests",
        "diagnostics",
        "document_facts",
        "draft_plan",
        "draft_search",
        "draft_strategy",
        "file_info",
        "find_code",
        "find_definition",
        "find_identifier_occurrences",
        "gather_context",
        "get_handoff",
        "get_template",
        "help",
        "imports",
        "index_status",
        "list_indexed_files",
        "list_templates",
        "outline_file",
        "parse",
        "projects",
        "proposal_status",
        "query_scope",
        "read_around",
        "read_indexed_range",
        "related_code",
        "relationships",
        "search_passages",
        "session_map",
        "suggest_view",
        "validate_draft",
    ];
    let mut actual = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("public native tool name"))
        .collect::<Vec<_>>();
    actual.sort_unstable();
    assert_eq!(actual, expected, "complete ordinary unified MCP catalog");
}

/// Independently reviewed canonical native read catalog. Annotation checks
/// remain separate so adding a read never licenses a management operation.
pub(crate) fn assert_native_mcp_catalog_names(tools: &[serde_json::Value]) {
    let expected = [
        "airk_answer",
        "airk_capabilities",
        "airk_code_facts",
        "airk_context",
        "airk_covering_tests",
        "airk_diagnostics",
        "airk_document_facts",
        "airk_file_info",
        "airk_find_code",
        "airk_help",
        "airk_imports",
        "airk_list_files",
        "airk_outline",
        "airk_parse",
        "airk_query_scope",
        "airk_read_file",
        "airk_references",
        "airk_related_code",
        "airk_relationships",
        "airk_search",
        "airk_session_map",
        "airk_status",
        "airk_symbols",
    ];
    let mut actual = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("canonical native tool name"))
        .collect::<Vec<_>>();
    actual.sort_unstable();
    assert_eq!(
        actual, expected,
        "complete canonical native MCP read catalog"
    );
}

fn diagnostic(stage: &str) {
    if std::env::var_os("AIRK_PROCESS_DIAGNOSTICS").is_some() {
        eprintln!("airk-service fixture: {stage}");
    }
}

pub struct Service {
    child: Mutex<Option<Child>>,
    reviewed: Option<reviewed::ReviewedService>,
    private_study_instance: Option<airk_core::identity::Incarnation>,
    /// The reviewed fixture's cached window (see [`Service::window`]).
    window: Mutex<Option<pipe::Window>>,
    owner: tempfile::TempDir,
    pub control: PathBuf,
    pub project: ProjectRegistration,
}

/// Run `future` on its own current-thread runtime on its own thread, so a
/// caller inside an async runtime does not nest runtimes.
pub fn block_on<T: Send>(
    future: impl std::future::Future<Output = anyhow::Result<T>> + Send,
) -> anyhow::Result<T> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?
                    .block_on(future)
            })
            .join()
            .map_err(|_| anyhow::anyhow!("fixture runtime thread panicked"))?
    })
}

pub(crate) async fn set_agent_tool(control: &Path, key: &str, enabled: bool) -> anyhow::Result<()> {
    use airk_core::agent_assist::settings::{SettingChange, SettingsApply};

    let Response::AgentSettings { document } = airk_cli::service_runtime::request(
        control,
        Method::AgentSettings {
            section: String::new(),
        },
    )
    .await?
    else {
        anyhow::bail!("fixture agent settings unavailable")
    };
    let response = airk_cli::service_runtime::request(
        control,
        Method::AgentSettingsApplyOwner {
            request: SettingsApply {
                expected_revision: document.revision,
                section: String::new(),
                changes: vec![SettingChange {
                    key: key.into(),
                    value: Some(serde_json::json!(enabled)),
                }],
                restore_all: false,
                remove_section: false,
            },
        },
    )
    .await?;
    anyhow::ensure!(
        matches!(response, Response::AgentSettings { .. }),
        "owner setting {key} was refused: {}",
        serde_json::to_string(&response)?
    );
    Ok(())
}

pub fn rpc(control: &Path, method: Method) -> Response {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(airk_cli::service_runtime::request(control, method))
        .unwrap()
}

/// Failure-only evidence from this test's owned native runtime. Preserve the
/// complete canonical result; raw details stay local and are filtered by job.
pub fn job_failure_diagnostics(control: &Path, job: &JobRecord) -> serde_json::Value {
    struct BoundedCapture(Vec<u8>);
    impl std::io::Write for BoundedCapture {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.0.len() + bytes.len() > (1 << 20) {
                return Err(std::io::Error::other(
                    "fixture raw diagnostic capture exceeds 1 MiB",
                ));
            }
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let observe = |method| match &runtime {
        Ok(runtime) => {
            match runtime.block_on(airk_cli::service_runtime::request(control, method)) {
                Ok(response) => serde_json::to_value(response).unwrap(),
                Err(error) => serde_json::json!({"diagnostic_rpc_error": format!("{error:#}")}),
            }
        }
        Err(error) => serde_json::json!({"diagnostic_runtime_error": error.to_string()}),
    };
    let configuration = observe(Method::ConfigurationResult { id: job.id });
    let worker = observe(Method::Worker {
        project: job.project,
    });
    let resources = observe(Method::Resources);
    let job_id = serde_json::to_value(job.id).unwrap();
    let mut exact_raw = None;
    let mut capture_error = None;
    for attempt in 0..3 {
        let mut capture = BoundedCapture(Vec::new());
        capture_error = airk_cli::service_logs::export_raw_to(control, &mut capture)
            .err()
            .map(|error| error.to_string());
        // Each raw record is independently bounded by the native producer.
        // Never print another job's paths/values or an unparsed partial record.
        for line in capture.0.split(|byte| *byte == b'\n') {
            if line.len() <= 64 << 10
                && let Ok(value) = serde_json::from_slice::<serde_json::Value>(line)
                && value["failure"]["job"] == job_id
            {
                exact_raw = Some(value);
            }
        }
        if exact_raw.is_some() || capture_error.is_some() || attempt == 2 {
            break;
        }
        // Worker status/log delivery can follow the terminal metadata receipt.
        std::thread::sleep(Duration::from_millis(50));
    }
    serde_json::json!({
        "configuration_result": configuration,
        "worker": worker,
        "resources": resources,
        "raw_job_error": exact_raw,
        "raw_capture_error": capture_error,
    })
}

pub fn native_command() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new(env!("CARGO_BIN_EXE_airksvc"));
        command.creation_flags(0x08000000);
        command
    }
    #[cfg(not(windows))]
    {
        Command::new(env!("CARGO_BIN_EXE_airksvc"))
    }
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn replacement_runtime_fixture_root(owner: &Path) -> anyhow::Result<PathBuf> {
    let root = owner.join(reviewed::REPLACEMENT_RUNTIME_FIXTURE);
    airk_cli::local_ipc::create_root(&root)?;
    airk_cli::local_ipc::create_root(&root.join("install-pointer"))?;
    Ok(root)
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn assert_runtime_fixture_pointer(owner: &Path, control: &Path) -> anyhow::Result<()> {
    let observation: serde_json::Value =
        serde_json::from_slice(&std::fs::read(owner.join("runtime-fixture-pointer.json"))?)?;
    let normalized_owner = owner
        .to_str()
        .and_then(|path| path.strip_prefix(r"\\?\"))
        .context("replacement fixture needs an ordinary absolute drive path")?;
    let expected_pointer = Path::new(normalized_owner)
        .join("install-pointer")
        .join("current.json");
    let expected_control = control.canonicalize()?;
    anyhow::ensure!(
        observation["class"] == "disposable_runtime"
            && observation["pointer"].as_str().map(Path::new) == Some(expected_pointer.as_path())
            && observation["control"].as_str().map(Path::new) == Some(expected_control.as_path()),
        "service did not prove its private install-pointer and control paths: {observation}"
    );
    Ok(())
}

/// Uses the same sealed private payload and actual native Genesis activation as
/// reviewed evidence fixtures, without constructing a background fixture owner.
pub fn installed_runtime_fixture(owner: &Path) -> anyhow::Result<(PathBuf, PathBuf, PathBuf)> {
    reviewed::installed_runtime(owner)
}

/// U93: the pre-split operations (`runtime`, `setup`, `uninstall`, `host`,
/// `service legacy`, the process-fixture workers) are reached only through
/// `airksvc __airk_role setup-interim` until Phase 7; other arguments pass as is.
pub fn interim<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let pre_split = matches!(
        args.first().copied(),
        Some(
            "runtime"
                | "setup"
                | "uninstall"
                | "host"
                | "project-worker"
                | "derived-worker"
                | "source-worker"
        )
    ) || args.starts_with(&["service", "legacy"]);
    if pre_split {
        ["__airk_role", "setup-interim"]
            .into_iter()
            .chain(args.iter().copied())
            .collect()
    } else {
        args.to_vec()
    }
}

pub fn fixture_command(owner: &Path, args: &[&str]) -> anyhow::Result<std::process::Output> {
    reviewed::fixture_command(owner, args)
}

pub fn observe_empty_installed_fixture(
    install: &Path,
    owner: &Path,
    label: &str,
) -> anyhow::Result<(
    airk_core::identity::Incarnation,
    airk_core::service_resources::ResourceSnapshot,
)> {
    reviewed::observe_empty_installed_fixture(install, owner, label)
}

pub fn observe_empty_stopped_fixture(
    control: &Path,
    owner: &Path,
    namespace: airk_core::identity::Incarnation,
) -> anyhow::Result<()> {
    reviewed::observe_empty_stopped_fixture(control, owner, namespace)
}

/// Stop only this private fixture's current namespace through canonical lifecycle receipts.
pub fn shutdown_installed_fixture(install: &Path, owner: &Path) -> anyhow::Result<()> {
    reviewed::shutdown_installed_fixture(install, owner)
}

pub fn setup_fixture_project(
    control: &Path,
    root: &Path,
    data: &Path,
    label: &str,
) -> anyhow::Result<ProjectRegistration> {
    reviewed::setup_project(control, root, data, label)
}

pub fn setup_fixture_project_scope(
    control: &Path,
    registration: &ProjectRegistration,
) -> anyhow::Result<ReviewedScope> {
    reviewed::scope_for_fixture_registration(control, registration)
}

impl Service {
    /// Attach only to the authenticated test service process that created this study receipt.
    pub fn private_study_host(host: &Path, root: &Path, data: &Path) -> anyhow::Result<Arc<Self>> {
        let host = host.canonicalize()?;
        let artifacts = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()?;
        anyhow::ensure!(
            host.starts_with(artifacts),
            "invalid private study directory"
        );
        let control = host.join("state/control").canonicalize()?;
        let receipt: serde_json::Value =
            serde_json::from_slice(&std::fs::read(host.join("ready.json"))?)?;
        let instance = serde_json::from_value(receipt["instance"].clone())?;
        let expected = std::env::var("AIRK_STUDY_4B_HOST_SHA256")?;
        anyhow::ensure!(
            receipt["schema"] == "airk.study.4b.host/1"
                && receipt["image_sha256"] == expected
                && Path::new(
                    receipt["control"]
                        .as_str()
                        .context("missing study control")?
                )
                .canonicalize()?
                    == control,
            "private study host receipt mismatch"
        );
        let observed = block_on(airk_cli::service_runtime::request_for_instance(
            &control,
            Method::Health,
            instance,
        ))?;
        let Response::Health { observation } = observed else {
            anyhow::bail!("private study health missing")
        };
        anyhow::ensure!(
            observation.instance == instance
                && observation.executable_sha256 == expected
                && receipt["pid"].as_u64() == Some(u64::from(observation.process_id))
                && observation.catalog_clock.is_some()
                && serde_json::to_value(observation.catalog_clock)?["namespace"]
                    == receipt["clock"]["namespace"],
            "private study host changed"
        );
        let project = setup_fixture_project(&control, root, data, "default")?;
        Ok(Arc::new(Self {
            child: Mutex::new(None),
            reviewed: None,
            private_study_instance: Some(instance),
            window: Mutex::new(None),
            owner: tempfile::tempdir()?,
            control,
            project,
        }))
    }

    /// Fresh catalog fixture backed by an owner-private installation.
    /// Existing indexed data must use an explicit retained-state test journey.
    pub fn reviewed(root: &Path, data: &Path, collection: &str) -> Arc<Self> {
        let mut owner = tempfile::tempdir().unwrap();
        // Activation can own a service even if a later setup assertion fails.
        // Only exact lifecycle settlement below authorizes directory cleanup.
        owner.disable_cleanup(true);
        let managed =
            reviewed::start(root, data, collection, owner.path()).unwrap_or_else(|error| {
                panic!(
                    "reviewed fixture failed; retained {}: {error:#}",
                    owner.path().display()
                )
            });
        let requested = (
            root.canonicalize().unwrap(),
            data.canonicalize().unwrap(),
            collection.into(),
        );
        let service = Arc::new(Self {
            child: Mutex::new(None),
            control: managed.control.clone(),
            project: managed.project.clone(),
            reviewed: Some(managed),
            private_study_instance: None,
            window: Mutex::new(None),
            owner,
        });
        let mut fixtures = FIXTURES.get_or_init(Default::default).lock().unwrap();
        fixtures.insert(requested, Arc::downgrade(&service));
        fixtures.insert(service.scope(), Arc::downgrade(&service));
        service
    }
    pub fn fixture_discovery(&self) -> ctl::FixtureDiscovery {
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        if let Some(managed) = &self.reviewed {
            return reviewed::fixture_discovery(managed);
        }
        Arc::new(|| airkctl::install::Discovery::NotFound)
    }

    pub fn configure_reviewed_foreground(&self, command: &mut Command) -> anyhow::Result<()> {
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        {
            let managed = self
                .reviewed
                .as_ref()
                .context("missing reviewed service fixture")?;
            reviewed::configure_i4_foreground(managed, command)?;
        }
        #[cfg(all(windows, not(all(debug_assertions, feature = "test-i4-fixture"))))]
        anyhow::bail!("reviewed foreground requires a debug test-i4-fixture build");
        #[cfg(not(windows))]
        let _ = command;
        Ok(())
    }

    pub fn shutdown_reviewed(&self) -> anyhow::Result<()> {
        if let Some(instance) = self.private_study_instance {
            let response = block_on(airk_cli::service_runtime::request_for_instance(
                &self.control,
                Method::Shutdown,
                instance,
            ))?;
            anyhow::ensure!(
                matches!(response, Response::Stopping),
                "private study host refused shutdown"
            );
            return Ok(());
        }
        reviewed::shutdown(
            self.reviewed
                .as_ref()
                .context("shutdown requires reviewed fixture")?,
        )
    }

    pub fn with_stopped_owner<T>(
        &self,
        callback: impl FnOnce(&ProjectRegistration) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        reviewed::with_stopped_owner(
            self.reviewed
                .as_ref()
                .context("offline policy requires reviewed fixture")?,
            callback,
        )
    }

    /// The reviewed fixture's Index and the Project (index set) holding it
    /// whole.
    pub fn reviewed_scope(&self) -> ReviewedScope {
        self.reviewed
            .as_ref()
            .expect("scoped evidence requires an explicit reviewed fixture")
            .scope
    }
    /// U110: the per-call HTTPS MCP scope naming this fixture's one index,
    /// read whole.
    pub fn open_scope(&self) -> http::Scope {
        http::Scope::indexes([self.reviewed_scope().index_id])
    }
    /// The open read (U105) of this fixture's one index through the pipe.
    pub fn open_tools(&self) -> Arc<pipe::PipeTools> {
        pipe::PipeTools::open(&self.control, &[self.reviewed_scope().index_id])
    }
    /// This fixture's window (W1/W4 over its Index and Project), renewed and
    /// granted at the current catalog revision. One window is kept per
    /// fixture and reopened when the service no longer knows it (restart or
    /// expiry). When the service refuses a new grant (for example after the
    /// Index was retired) the live window keeps its previous grant, so a read
    /// observes how the service treats that earlier authority.
    pub fn window(&self) -> anyhow::Result<pipe::Window> {
        let scope = self.reviewed_scope();
        let control = self.control.clone();
        let mut cached = self.window.lock().unwrap();
        let previous = cached.clone();
        let started = Instant::now();
        let window = block_on(async move {
            // Diagnostic seam: a failed renewal is kept so a later open failure names both.
            let mut renewal = None;
            if let Some(mut window) = previous {
                match pipe::renew(&control, &window).await {
                    Ok(()) => {
                        if let Err(error) = pipe::regrant(&control, &mut window).await {
                            eprintln!(
                                "reviewed fixture window keeps its previous grant: {error:#}"
                            );
                        }
                        return Ok(window);
                    }
                    Err(error) => renewal = Some(format!("{error:#}")),
                }
            }
            pipe::open_window(
                &control,
                "reviewed fixture",
                vec![scope.index_id],
                vec![scope.project_id],
            )
            .await
            .with_context(|| {
                format!(
                    "reviewed fixture window open failed after {:?} (control {}, previous window renewal: {})",
                    started.elapsed(),
                    control.display(),
                    renewal.as_deref().unwrap_or("none cached"),
                )
            })
        })?;
        *cached = Some(window.clone());
        Ok(window)
    }
    pub fn install_dir(&self) -> &Path {
        &self
            .reviewed
            .as_ref()
            .expect("installed root requires reviewed fixture")
            .install
    }
    pub fn retire_index(&self) -> anyhow::Result<serde_json::Value> {
        reviewed::retire_index(
            self.reviewed
                .as_ref()
                .context("retirement requires reviewed fixture")?,
        )
    }
    pub fn installed_command(&self, root: &Path, data: &Path, collection: &str) -> Command {
        let managed = self
            .reviewed
            .as_ref()
            .expect("installed command requires reviewed fixture");
        let mut command = Command::new(&managed.executable);
        reviewed::git_environment(&mut command, self.owner.path());
        #[cfg(windows)]
        {
            reviewed::configure_runtime_fixture(&mut command, self.owner.path())
                .unwrap_or_else(|error| panic!("owned runtime fixture refused: {error:#}"));
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        // U93: the pre-split operations this builder still drives sit behind
        // the interim selector, which precedes their global arguments.
        command.args(["__airk_role", "setup-interim"]);
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        command.arg("--service-runtime-dir").arg(&managed.control);
        #[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
        command.arg("--service-install-dir").arg(&managed.install);
        command
            .arg("--root")
            .arg(root)
            .arg("--data-dir")
            .arg(data)
            .args(["--collection", collection]);
        command
    }
    pub fn additional_project(
        &self,
        root: &Path,
        data: &Path,
        collection: &str,
    ) -> anyhow::Result<ProjectRegistration> {
        if self.private_study_instance.is_some() {
            let scope = PathBuf::from(
                std::env::var_os("AIRK_STUDY_4B_SCOPE_ROOT").context("missing study scope")?,
            )
            .canonicalize()?;
            anyhow::ensure!(
                root.canonicalize()?.starts_with(&scope)
                    && data.canonicalize()?.starts_with(&scope),
                "study registration escaped the assigned campaign root"
            );
            return setup_fixture_project(&self.control, root, data, collection);
        }
        reviewed::additional_project(
            self.reviewed
                .as_ref()
                .context("additional canonical Index requires reviewed fixture")?,
            root,
            data,
            collection,
        )
    }
    pub fn start(root: &Path, data: &Path, collection: &str) -> Arc<Self> {
        let owner = tempfile::tempdir().unwrap();
        Self::start_owned(root, data, collection, owner)
    }
    pub fn in_owner(
        root: &Path,
        data: &Path,
        collection: &str,
        owner: tempfile::TempDir,
    ) -> Arc<Self> {
        Self::start_owned(root, data, collection, owner)
    }
    fn start_owned(
        root: &Path,
        data: &Path,
        collection: &str,
        owner: tempfile::TempDir,
    ) -> Arc<Self> {
        #[cfg(windows)]
        let (executable, fixture_root, control) = foreground_fixture(owner.path())
            .unwrap_or_else(|error| panic!("owned service fixture refused: {error:#}"));
        #[cfg(not(windows))]
        let control = owner.path().join("control");
        let project = airk_kernel::service_projects::registration(root, data, collection).unwrap();
        let log = std::fs::File::create(owner.path().join("stderr")).unwrap();
        let diagnostics = std::env::var_os("AIRK_PROCESS_DIAGNOSTICS").is_some();
        #[cfg(windows)]
        let mut command = Command::new(executable);
        #[cfg(not(windows))]
        let mut command = native_command();
        command.args(["__airk_role", "service-foreground"]);
        #[cfg(windows)]
        command.arg("--fixture-i4-root").arg(fixture_root);
        diagnostic("service process starting");
        command
            .arg("--runtime-dir")
            .arg(&control)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(if diagnostics {
                Stdio::piped()
            } else {
                Stdio::from(log)
            });
        let mut child = command.spawn().unwrap();
        if diagnostics && let Some(stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if line.starts_with("airk-process:") {
                        eprintln!("airk-service child: {line}");
                    }
                }
            });
        }
        diagnostic("service process started; probing health");
        // Install the guard immediately so failed assertions still reap the owned child.
        let service = Arc::new(Self {
            child: Mutex::new(Some(child)),
            reviewed: None,
            private_study_instance: None,
            window: Mutex::new(None),
            owner,
            control,
            project,
        });
        let until = Instant::now() + Duration::from_secs(60);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut health_probe_logged = false;
        loop {
            if !health_probe_logged {
                diagnostic("first health request started");
                health_probe_logged = true;
            }
            if matches!(
                runtime.block_on(airk_cli::service_runtime::request(
                    &service.control,
                    Method::Health
                )),
                Ok(Response::Health { .. })
            ) {
                diagnostic("health request returned ready");
                break;
            }
            assert!(
                Instant::now() < until,
                "native fixture startup failed: {}",
                std::fs::read_to_string(service.owner.path().join("stderr")).unwrap_or_default()
            );
            assert!(
                service
                    .child
                    .lock()
                    .unwrap()
                    .as_mut()
                    .unwrap()
                    .try_wait()
                    .unwrap()
                    .is_none(),
                "fixture service exited"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        diagnostic("registration request started");
        let registered = service.request(Method::Register {
            project: service.project.clone(),
        });
        diagnostic("registration request returned");
        assert!(
            matches!(&registered, Response::Registered { project } if project.registration == service.project)
                || matches!(&registered, Response::Failure { code } if code == "registry_response_unknown_retry_with_key"),
            "fixture registration failed: {}; stderr: {}",
            serde_json::to_string(&registered).unwrap(),
            std::fs::read_to_string(service.owner.path().join("stderr")).unwrap_or_default()
        );
        // An explicit unknown response does not prove whether registration
        // committed. Observe its exact binding; never replay the mutation.
        loop {
            let observed = service.request(Method::Projects {
                after: None,
                revision: None,
                limit: 32,
            });
            if matches!(&observed, Response::Projects { page } if page.projects.iter().any(|project| project.registration == service.project))
            {
                break;
            }
            assert!(
                Instant::now() < until
                    && matches!(&observed, Response::Failure { code } if matches!(code.as_str(), "registry_busy" | "registry_response_unknown_retry_with_key")),
                "fixture registration was not observed: {}; initial response: {}",
                serde_json::to_string(&observed).unwrap(),
                serde_json::to_string(&registered).unwrap()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        FIXTURES
            .get_or_init(Default::default)
            .lock()
            .unwrap()
            .insert(service.scope(), Arc::downgrade(&service));
        service
    }

    fn scope(&self) -> Scope {
        (
            PathBuf::from(&self.project.root),
            PathBuf::from(&self.project.data_root),
            self.project.collection.clone(),
        )
    }
    pub fn request(&self, method: Method) -> Response {
        if let Some(instance) = self.private_study_instance {
            return block_on(airk_cli::service_runtime::request_for_instance(
                &self.control,
                method,
                instance,
            ))
            .expect("private study instance");
        }
        rpc(&self.control, method)
    }
    pub fn request_until(&self, method: Method, until: Instant) -> anyhow::Result<Response> {
        anyhow::ensure!(
            Instant::now() < until,
            "fixture metadata deadline exhausted"
        );
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                tokio::time::timeout_at(until.into(), async {
                    if let Some(instance) = self.private_study_instance {
                        airk_cli::service_runtime::request_for_instance(
                            &self.control,
                            method,
                            instance,
                        )
                        .await
                    } else {
                        airk_cli::service_runtime::request(&self.control, method).await
                    }
                })
                .await
                .context("fixture metadata deadline exhausted")?
            })
    }
    // Fixture setup may outlive one bounded metadata response. Only these
    // read-only operations and receipt-keyed mutations may be repeated, with
    // the complete original request retained across every attempt. Tests of
    // failure responses keep using request() directly.
    pub fn metadata(&self, method: Method, until: Instant) -> Response {
        assert!(matches!(
            &method,
            Method::RequestEpoch
                | Method::Job { .. }
                | Method::Plan { .. }
                | Method::Enqueue { .. }
                | Method::ConfigureProject { .. }
                | Method::PlanCreate { .. }
                | Method::Progress { .. }
                | Method::Watch { .. }
                | Method::Inspection { .. }
        ));
        loop {
            assert!(
                Instant::now() < until,
                "fixture metadata deadline exhausted"
            );
            let response = self
                .request_until(method.clone(), until)
                .expect("fixture metadata request failed");
            if matches!(&response, Response::Failure { code } if matches!(code.as_str(), "registry_busy" | "registry_response_unknown_retry_with_key"))
                && Instant::now() + Duration::from_millis(25) < until
            {
                std::thread::sleep(Duration::from_millis(25));
                continue;
            }
            return response;
        }
    }
    pub fn key(&self) -> RequestKey {
        let response = self.metadata(
            Method::RequestEpoch,
            Instant::now() + Duration::from_secs(60),
        );
        let Response::RequestEpoch { namespace, epoch } = response else {
            panic!(
                "request epoch unavailable: {}",
                serde_json::to_string(&response).unwrap()
            )
        };
        RequestKey {
            namespace,
            epoch,
            nonce: airk_kernel::service_broker::new_instance_id().unwrap(),
        }
    }
    pub fn wait(&self, id: airk_core::identity::Sha256Digest) -> JobRecord {
        let job = self.wait_outcome(id);
        assert!(
            matches!(job.outcome, Some(JobOutcome::Succeeded { .. })),
            "native job failed: {job:?}"
        );
        job
    }
    pub fn wait_outcome(&self, id: airk_core::identity::Sha256Digest) -> JobRecord {
        self.wait_outcome_until(id, Instant::now() + Duration::from_secs(90))
    }
    pub(super) fn wait_outcome_until(
        &self,
        id: airk_core::identity::Sha256Digest,
        until: Instant,
    ) -> JobRecord {
        loop {
            let response = self.metadata(Method::Job { id }, until);
            let Response::Job { job } = response else {
                panic!(
                    "job receipt unavailable: {}",
                    serde_json::to_string(&response).unwrap()
                )
            };
            if job.outcome.is_some() {
                if matches!(job.outcome, Some(JobOutcome::Failed { .. })) {
                    eprintln!(
                        "native failed-job evidence: {}",
                        job_failure_diagnostics(&self.control, &job)
                    );
                }
                return job;
            }
            if Instant::now() >= until {
                panic!("native job timed out at original observation deadline: {job:?}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    pub fn job(&self, kind: JobKind) -> JobRecord {
        let request = Method::Enqueue {
            project: self.project.binding,
            caller: airk_kernel::service_broker::new_instance_id().unwrap(),
            key: self.key(),
            kind,
        };
        let response = self.metadata(request, Instant::now() + Duration::from_secs(60));
        let Response::Job { job } = response else {
            panic!(
                "job not accepted: {}",
                serde_json::to_string(&response).unwrap()
            )
        };
        self.wait(job.id)
    }
    // A successful text Index receipt can precede its automatically scheduled
    // semantic publication. Baseline fixtures observe that native work; they
    // never enqueue a second mutation or disable the selected model.
    pub fn background_pending_until(
        &self,
        project: airk_core::service::ProjectBinding,
        until: Instant,
    ) -> anyhow::Result<bool> {
        // Progress exposes accepted jobs, not the native owner's durable future
        // phase flags. After its idle sample and a completed source watermark,
        // inspect those existing canonical flags before pinning a baseline.
        // This is strictly read-only fixture observation, never job injection.
        let registry = airk_store::service::registry::ServiceRegistry::open_saved_before(
            &self.control,
            Some(until),
        )?;
        if registry.project_background_pending(project)? {
            return Ok(true);
        }
        let mut after = None;
        loop {
            anyhow::ensure!(
                Instant::now() < until,
                "native background observation deadline exhausted"
            );
            // Include a just-claimed Running job whose first cached Progress
            // sample has not arrived. Paused pending jobs remain in Progress's
            // complete queued list, checked by the caller's native barrier.
            let page = registry.pending_project_page(after, 32)?;
            anyhow::ensure!(
                Instant::now() < until,
                "native background observation deadline exhausted"
            );
            for seen in &page {
                if *seen == project {
                    return Ok(true);
                }
                if *seen > project {
                    return Ok(false);
                }
            }
            if page.len() < 32 {
                return Ok(false);
            }
            let next = *page.last().context("native background cursor missing")?;
            anyhow::ensure!(
                after.is_none_or(|old| next > old),
                "native background cursor did not advance"
            );
            after = Some(next);
        }
    }
    pub fn settle_reviewed_index(
        &self,
        root: &Path,
        data: &Path,
        until: Instant,
    ) -> anyhow::Result<()> {
        if self.reviewed.is_none() {
            return Ok(());
        }
        let mut last = None::<String>;
        loop {
            // Report the last observation, never a bare deadline (split Phase 4).
            anyhow::ensure!(
                Instant::now() + Duration::from_secs(2) < until,
                "reviewed Index work did not settle; last progress: {}",
                last.as_deref().unwrap_or("none observed")
            );
            let progress = self.metadata(
                Method::Progress {
                    project: self.project.binding,
                },
                until,
            );
            last = serde_json::to_string(&progress).ok();
            let Response::Progress {
                project,
                observation,
                pending_job,
                queued_jobs,
                queue_truncated,
                ..
            } = &progress
            else {
                anyhow::bail!(
                    "native Index progress unavailable: {}",
                    serde_json::to_string(&progress)?
                );
            };
            anyhow::ensure!(
                *project == self.project.binding,
                "Index progress crossed project"
            );
            anyhow::ensure!(
                pending_job
                    .as_ref()
                    .is_none_or(|job| job.project == self.project.binding)
                    && queued_jobs
                        .iter()
                        .all(|job| job.project == self.project.binding)
                    && observation
                        .as_ref()
                        .is_none_or(|value| value.job.project == self.project.binding),
                "native Index progress contains crossed job"
            );
            let idle = pending_job.is_none()
                && queued_jobs.is_empty()
                && *queue_truncated == Some(false)
                && observation.as_ref().is_none_or(|value| {
                    !matches!(
                        value.job.state,
                        airk_core::service::JobState::Pending
                            | airk_core::service::JobState::Running
                    )
                });
            let watch = self.metadata(
                Method::Watch {
                    project: self.project.binding,
                },
                until,
            );
            let Response::Watch {
                project,
                observation: watch,
            } = watch
            else {
                anyhow::bail!(
                    "native Index watch unavailable: {}",
                    serde_json::to_string(&watch)?
                );
            };
            anyhow::ensure!(
                project == self.project.binding,
                "Index watch crossed project"
            );
            watch.validate()?;
            anyhow::ensure!(
                watch.failure.is_none() && !watch.automatic_retries_exhausted,
                "native Index source watch failed: {watch:?}"
            );
            // IndexSetup Ready seals the catalog/storage transaction; its initial
            // source job can still be pending. Observe that job's native state
            // before evidence exists instead of retrying a nonretryable read.
            let inspection = self.metadata(
                Method::Inspection {
                    project: self.project.binding,
                },
                until,
            );
            let Response::Inspection {
                project,
                observation,
                ..
            } = &inspection
            else {
                anyhow::bail!(
                    "native Index inspection unavailable: {}",
                    serde_json::to_string(&inspection)?
                );
            };
            anyhow::ensure!(
                *project == self.project.binding
                    && observation
                        .as_ref()
                        .is_none_or(|value| value.snapshot.project == self.project.binding),
                "Index inspection crossed project"
            );
            let indexed = observation.as_ref().is_some_and(|value| {
                value.snapshot.index_state == airk_core::service_inspection::IndexState::Ready
                    && value.snapshot.publication.is_some()
            });
            if !idle || watch.completed_revision != watch.requested_revision || !indexed {
                last = Some(format!(
                    "idle={idle} indexed={indexed} watch={watch:?} inspection={}",
                    serde_json::to_string(&inspection)?
                ));
                anyhow::ensure!(
                    Instant::now() + Duration::from_millis(25) < until,
                    "native initial Index did not settle: progress={},watch={watch:?},inspection={}",
                    serde_json::to_string(&progress)?,
                    serde_json::to_string(&inspection)?
                );
                std::thread::sleep(Duration::from_millis(25));
                continue;
            }
            if self.background_pending_until(self.project.binding, until)? {
                last = Some("background phase pending".into());
                anyhow::ensure!(
                    Instant::now() + Duration::from_millis(25) < until,
                    "native background phase did not settle"
                );
                std::thread::sleep(Duration::from_millis(25));
                continue;
            }
            let envelope = call_until(
                root,
                data,
                &self.project.collection,
                &["tools", "call", "airk_diagnostics"],
                until,
            )?;
            anyhow::ensure!(envelope["isError"] != true, "{envelope}");
            let status: serde_json::Value = serde_json::from_str(
                envelope["content"][0]["text"]
                    .as_str()
                    .context("Index diagnostic content missing")?,
            )?;
            if !read_retry::publication_pending(
                &status,
                &self.project.collection,
                &self.project.binding.to_string(),
            )? {
                let semantic: airk_core::readiness::SemanticReadiness =
                    serde_json::from_value(status["semantic_readiness"].clone())?;
                anyhow::ensure!(
                    semantic.state != airk_core::readiness::SemanticState::Failed,
                    "native Index semantic work failed: {status}"
                );
                if idle
                    && watch.completed_revision == watch.requested_revision
                    && matches!(
                        semantic.state,
                        airk_core::readiness::SemanticState::Ready
                            | airk_core::readiness::SemanticState::Disabled
                    )
                {
                    return Ok(());
                }
            }
            anyhow::ensure!(
                Instant::now() + Duration::from_millis(25) < until,
                "native Index settlement deadline exhausted: {status}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    #[cfg(feature = "local-inference")]
    pub fn wait_semantic(&self, artifacts: u64) -> anyhow::Result<serde_json::Value> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let connection: Arc<dyn airk_mcp::remote::RemoteTools> = if self.reviewed.is_some()
                {
                    self.open_tools()
                } else {
                    airk_cli::project_client::tools(self.control.clone(), self.project.binding)
                };
                let deadline = Instant::now() + Duration::from_secs(90);
                loop {
                    let envelope = tokio::time::timeout_at(
                        deadline.into(),
                        connection.call(
                            "airk_diagnostics".into(),
                            serde_json::json!({"response_mode":"full"})
                                .as_object()
                                .unwrap()
                                .clone(),
                        ),
                    )
                    .await??;
                    anyhow::ensure!(
                        Instant::now() < deadline,
                        "semantic observation deadline exhausted"
                    );
                    if let Some(retry) = read_retry::within(&envelope, deadline) {
                        tokio::time::sleep(retry.delay).await;
                        continue;
                    }
                    anyhow::ensure!(envelope["isError"] != true, "{envelope}");
                    let status: serde_json::Value =
                        serde_json::from_str(envelope["content"][0]["text"].as_str().unwrap())?;
                    if !read_retry::publication_pending(
                        &status,
                        &self.project.collection,
                        &self.project.binding.to_string(),
                    )? {
                        let readiness: airk_core::readiness::SemanticReadiness =
                            serde_json::from_value(status["semantic_readiness"].clone())?;
                        anyhow::ensure!(
                            readiness.state != airk_core::readiness::SemanticState::Failed,
                            "semantic phase failed"
                        );
                        if readiness.state == airk_core::readiness::SemanticState::Ready
                            && readiness.completed_artifacts == artifacts
                        {
                            return Ok(status);
                        }
                    }
                    anyhow::ensure!(
                        Instant::now() < deadline,
                        "semantic work did not complete: {}",
                        read_retry::status_summary(&status)
                    );
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            })
    }
    pub fn configure(&self, draft: airk_cli::service_configuration::Draft) {
        self.job(JobKind::Inspect);
        // The service authenticates the native engine image. The test harness
        // has a different image, so exercise the actual CLI preparation path
        // (`airk service prepare-configuration`) rather than weakening that
        // identity check for in-process fixtures.
        let prepared = ctl::Ctl::new()
            .args(["service", "prepare-configuration", "--runtime-dir"])
            .arg(&self.control)
            .arg("--service-project")
            .arg(self.project.binding.to_string())
            .input(serde_json::to_vec(&draft).unwrap())
            .output()
            .unwrap();
        assert!(
            prepared.status.success(),
            "native configuration preparation failed: stdout={} stderr={}",
            String::from_utf8_lossy(&prepared.stdout),
            String::from_utf8_lossy(&prepared.stderr)
        );
        let request = serde_json::from_slice(&prepared.stdout).unwrap();
        let request = Method::ConfigureProject {
            project: self.project.binding,
            caller: airk_kernel::service_broker::new_instance_id().unwrap(),
            key: self.key(),
            request: Box::new(request),
        };
        let response = self.metadata(request, Instant::now() + Duration::from_secs(60));
        let Response::Job { job } = response else {
            panic!(
                "configuration not accepted: {}",
                serde_json::to_string(&response).unwrap()
            )
        };
        self.wait(job.id);
    }

    pub fn repair(&self, operation: airk_core::service_maintenance::RepairOperation) {
        use airk_core::service_maintenance::{PlanPhase, RepairRequest, RepairSelection};
        let request = Method::PlanCreate {
            caller: airk_kernel::service_broker::new_instance_id().unwrap(),
            key: self.key(),
            request: RepairRequest {
                selection: RepairSelection::Selected(vec![self.project.binding]),
                operation,
            },
        };
        let response = self.metadata(request, Instant::now() + Duration::from_secs(60));
        let Response::Plan { plan } = response else {
            panic!(
                "repair preview not accepted: {}",
                serde_json::to_string(&response).unwrap()
            )
        };
        let until = Instant::now() + Duration::from_secs(90);
        let preview = loop {
            let Response::Plan { plan } = self.metadata(Method::Plan { id: plan.id }, until) else {
                panic!("preview lost")
            };
            if plan.phase == PlanPhase::Ready {
                break plan;
            }
            assert!(Instant::now() < until, "preview did not settle: {plan:?}");
            std::thread::sleep(Duration::from_millis(25));
        };
        assert!(matches!(
            self.request(Method::PlanExecute {
                id: preview.id,
                preview: preview.preview_digest.unwrap(),
                allow_fallback: false
            }),
            Response::Plan { .. }
        ));
        loop {
            let Response::Plan { plan } = self.metadata(Method::Plan { id: preview.id }, until)
            else {
                panic!("repair receipt lost")
            };
            if plan.phase == PlanPhase::Finished {
                assert_eq!(
                    plan.outcome,
                    Some(airk_core::service_maintenance::PlanOutcome::Succeeded),
                    "{plan:?}"
                );
                break;
            }
            assert!(Instant::now() < until, "repair did not settle: {plan:?}");
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

pub fn bind_data(control: &Path, data: &Path) -> anyhow::Result<()> {
    airk_cli::local_ipc::prepare_root(control)?;
    let registry = airk_store::service::registry::ServiceRegistry::open(
        control,
        airk_kernel::service_broker::new_instance_id()?,
    )?;
    airk_store::service::data_scope::bind(data, control, registry.incarnation()?)?;
    Ok(())
}

/// Give a standalone service its own disposable runtime layout on Windows.
pub fn runtime_control(owner: &Path, name: &str) -> anyhow::Result<PathBuf> {
    let root = owner.join(name);
    #[cfg(windows)]
    {
        airk_cli::local_ipc::prepare_root(&root)?;
        airk_cli::local_ipc::prepare_root(&root.join("install-pointer"))?;
        let state = root.join("state");
        airk_cli::local_ipc::prepare_root(&state)?;
        let control = state.join("control");
        airk_cli::local_ipc::prepare_root(&control)?;
        Ok(control)
    }
    #[cfg(not(windows))]
    Ok(root)
}

/// Bind an explicit foreground child to the reviewed standalone runtime guard.
pub fn configure_runtime_child(command: &mut Command, control: &Path) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let root = control
            .parent()
            .and_then(Path::parent)
            .filter(|root| root.join("state/control") == control)
            .ok_or_else(|| {
                anyhow::anyhow!("standalone fixture must use its private state/control")
            })?;
        reviewed::configure_runtime_fixture(command, root)?;
    }
    #[cfg(not(windows))]
    let _ = (command, control);
    Ok(())
}

/// A foreground service on a private control root with no project: the
/// service an `airk` command needs when the pre-split `airk` command ran
/// offline (model catalog, Explorer drafts). Dropping it stops the child.
pub struct BareService {
    child: Child,
    owner: tempfile::TempDir,
    pub control: PathBuf,
}

impl BareService {
    pub fn start() -> Self {
        let owner = tempfile::tempdir().unwrap();
        let control = runtime_control(owner.path(), "control").unwrap();
        let log = std::fs::File::create(owner.path().join("stderr")).unwrap();
        let mut command = native_command();
        configure_runtime_child(&mut command, &control).unwrap();
        let child = command
            .args(["__airk_role", "service-foreground", "--runtime-dir"])
            .arg(&control)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log))
            .spawn()
            .unwrap();
        let mut service = Self {
            child,
            owner,
            control,
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            if matches!(
                runtime.block_on(airk_cli::service_runtime::request(
                    &service.control,
                    Method::Health
                )),
                Ok(Response::Health { .. })
            ) {
                return service;
            }
            assert!(
                Instant::now() < until && service.child.try_wait().unwrap().is_none(),
                "bare fixture service did not start: {}",
                std::fs::read_to_string(service.owner.path().join("stderr")).unwrap_or_default()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for BareService {
    fn drop(&mut self) {
        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            let _ = runtime.block_on(airk_cli::service_runtime::request(
                &self.control,
                Method::Shutdown,
            ));
        }
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            if Instant::now() >= until {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        if self.private_study_instance.is_some() {
            return;
        }
        let retain_http = self.control.join("http-fixture-failure.json").exists();
        if retain_http {
            self.owner.disable_cleanup(true);
        }
        if let Some(managed) = &self.reviewed {
            match reviewed::shutdown(managed) {
                Ok(()) if !retain_http => self.owner.disable_cleanup(false),
                Ok(()) => eprintln!(
                    "HTTP fixture failure evidence retained at {}",
                    self.owner.path().display()
                ),
                Err(error) => eprintln!(
                    "reviewed fixture cleanup uncertain; retained {}: {error:#}",
                    self.owner.path().display()
                ),
            }
            return;
        }
        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            let _ = runtime.block_on(airk_cli::service_runtime::request(
                &self.control,
                Method::Shutdown,
            ));
        }
        let child = self.child.get_mut().unwrap().as_mut().unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            if child.try_wait().ok().flatten().is_some() {
                return;
            }
            if Instant::now() >= until {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

fn fixture(root: &Path, data: &Path, collection: &str) -> Option<Arc<Service>> {
    let scope = (
        root.canonicalize().unwrap_or_else(|_| root.into()),
        data.canonicalize().unwrap_or_else(|_| data.into()),
        collection.into(),
    );
    FIXTURES
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .get(&scope)
        .and_then(Weak::upgrade)
}

pub fn http_fixture(root: &Path, data: &Path, collection: &str) -> Arc<Service> {
    let service = fixture(root, data, collection).expect("HTTP fixture binding missing");
    assert!(
        service.reviewed.is_some(),
        "HTTP evidence requires an explicit reviewed fixture"
    );
    service
}

#[cfg(windows)]
fn foreground_fixture(owner: &Path) -> anyhow::Result<(PathBuf, PathBuf, PathBuf)> {
    #[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
    {
        let client = i4_fixture::isolated_client(std::env::var_os("AIRK_ISOLATED_FIXTURE_CLIENT"))?;
        Ok(i4_fixture::I4Fixture::prepare(owner, &client)?.retain_under_parent())
    }
    #[cfg(not(all(debug_assertions, feature = "test-i4-fixture")))]
    {
        let _ = owner;
        anyhow::bail!("owned HTTP service requires a debug test-i4-fixture build")
    }
}

/// An `airk` invocation (in process) for this scope's fixture: its control
/// root and project binding, or, without a fixture, a control root that does
/// not exist so the command is refused as the absent installation was.
pub fn command(root: &Path, data: &Path, collection: &str) -> ctl::Ctl {
    let service = fixture(root, data, collection);
    let mut command = ctl::Ctl::new();
    if let Some(service) = &service {
        command
            .with_fixture_discovery(service.fixture_discovery())
            .arg("--root")
            .arg(&service.project.root)
            .arg("--data-dir")
            .arg(&service.project.data_root)
            .args([
                "--collection",
                &service.project.collection,
                "--service-runtime-dir",
            ])
            .arg(&service.control)
            .arg("--service-project")
            .arg(service.project.binding.to_string());
    } else {
        command
            .arg("--root")
            .arg(root)
            .arg("--data-dir")
            .arg(data)
            .args(["--collection", collection])
            .arg("--service-runtime-dir")
            .arg(data.join("not-an-installed-runtime"));
    }
    command
        .env("AIRK_MCP_RESPONSE_MODE", "full")
        .env("AIRK_USAGE_MODE", "disabled");
    command
}

pub fn reviewed_scope(root: &Path, data: &Path, collection: &str) -> anyhow::Result<ReviewedScope> {
    let service = fixture(root, data, collection).context("reviewed fixture binding missing")?;
    anyhow::ensure!(
        service.reviewed.is_some(),
        "scoped read requires an explicit reviewed fixture"
    );
    Ok(service.reviewed_scope())
}

/// A further reviewed Index set up on the same service (`additional_project`)
/// gets its own Project holding it whole, as the fixture's first one does.
pub fn reviewed_project_scope(control: &Path, project: &ProjectRegistration) -> ReviewedScope {
    reviewed::reviewed_scope(control, project).expect("canonical reviewed scope failed")
}

pub fn scoped_command(root: &Path, data: &Path, collection: &str) -> ctl::Ctl {
    let service = fixture(root, data, collection).expect("scoped read has no owned fixture");
    service
        .reviewed
        .as_ref()
        .expect("scoped read requires explicit reviewed fixture");
    // The reviewed scope is read through this fixture's window selection over
    // its Index and Project, the `airk session` route.
    let window = service
        .window()
        .unwrap_or_else(|error| panic!("reviewed fixture window selection failed: {error:#}"));
    let mut command = ctl::Ctl::new();
    command
        .window(window)
        .arg("--service-runtime-dir")
        .arg(&service.control)
        .env("AIRK_MCP_RESPONSE_MODE", "full")
        .env("AIRK_USAGE_MODE", "disabled");
    command
}

/// The pre-split `airk` user command line for this scope, kept only for the
/// Phase 3 parity tests that run the old command beside `airkctl` (split
/// Phase 4 deletes them with the user tree). Every other test uses `command`.
pub fn legacy_airk_command(root: &Path, data: &Path, collection: &str) -> Command {
    let service = fixture(root, data, collection);
    let mut command = if let Some(managed) = service.as_ref().and_then(|s| s.reviewed.as_ref()) {
        let mut command = Command::new(&managed.executable);
        reviewed::git_environment(
            &mut command,
            managed
                .install
                .parent()
                .expect("reviewed fixture owner missing"),
        );
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command
    } else {
        native_command()
    };
    // U93: interim selector first (see `installed_command`).
    command.args(["__airk_role", "setup-interim"]);
    if let Some(service) = &service {
        command
            .arg("--root")
            .arg(&service.project.root)
            .arg("--data-dir")
            .arg(&service.project.data_root)
            .args([
                "--collection",
                &service.project.collection,
                "--service-runtime-dir",
            ])
            .arg(&service.control)
            .arg("--service-project")
            .arg(service.project.binding.to_string());
    } else {
        command
            .arg("--root")
            .arg(root)
            .arg("--data-dir")
            .arg(data)
            .args(["--collection", collection])
            .arg("--service-install-dir")
            .arg(data.join("not-an-installed-runtime"));
    }
    command
        .env("AIRK_MCP_RESPONSE_MODE", "full")
        .env("AIRK_USAGE_MODE", "disabled");
    command
}

/// Evidence reads use the reviewed window selection; owner mutations retain their
/// independent native control arguments. Legacy fixtures remain explicit.
pub fn evidence_command(root: &Path, data: &Path, collection: &str) -> ctl::Ctl {
    if fixture(root, data, collection).is_some_and(|service| service.reviewed.is_some()) {
        scoped_command(root, data, collection)
    } else {
        command(root, data, collection)
    }
}

fn evidence_arguments(args: &[&str]) -> bool {
    args.starts_with(&["tools", "call"])
        || matches!(
            args.first(),
            Some(
                &("status"
                    | "search"
                    | "files"
                    | "read"
                    | "info"
                    | "outline"
                    | "symbol"
                    | "imports"
                    | "facts"
                    | "refs"
                    | "context"
                    | "code-facts"
                    | "relationships"
                    | "tests"
                    | "find"
                    | "related"
                    | "map")
            )
        )
}

pub fn scoped_call(
    root: &Path,
    data: &Path,
    collection: &str,
    args: &[&str],
) -> anyhow::Result<serde_json::Value> {
    let output = read_retry::output(scoped_command(root, data, collection).args(args))?;
    anyhow::ensure!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

pub fn call(
    root: &Path,
    data: &Path,
    collection: &str,
    args: &[&str],
) -> anyhow::Result<serde_json::Value> {
    call_until(
        root,
        data,
        collection,
        args,
        Instant::now() + Duration::from_secs(60),
    )
}

pub fn published_status(
    root: &Path,
    data: &Path,
    collection: &str,
) -> anyhow::Result<serde_json::Value> {
    let project = airk_kernel::service_projects::registration(root, data, collection)?
        .binding
        .to_string();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let response = call_until(
            root,
            data,
            collection,
            &["tools", "call", "airk_diagnostics"],
            deadline,
        )?;
        let value = serde_json::from_str(
            response["content"][0]["text"]
                .as_str()
                .context("diagnostic status payload missing")?,
        )?;
        anyhow::ensure!(
            Instant::now() < deadline,
            "publication observation deadline exhausted"
        );
        if !read_retry::publication_pending(&value, collection, &project)? {
            return Ok(value);
        }
        anyhow::ensure!(
            Instant::now() + Duration::from_millis(25) < deadline,
            "published status unavailable at deadline; cause unknown: {}",
            read_retry::status_summary(&value)
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn call_until(
    root: &Path,
    data: &Path,
    collection: &str,
    args: &[&str],
    deadline: Instant,
) -> anyhow::Result<serde_json::Value> {
    let mut invocation_started = false;
    let mut invocation_returned = false;
    let read = evidence_arguments(args);
    let output = loop {
        if !invocation_started {
            diagnostic("first native CLI invocation started");
            invocation_started = true;
        }
        let mut native = if read {
            evidence_command(root, data, collection)
        } else {
            command(root, data, collection)
        };
        let output = read_retry::once_until(&*native.args(args), deadline)?;
        if !invocation_returned {
            diagnostic("native CLI invocation returned");
            invocation_returned = true;
        }
        // Evidence commands are read-only. A typed rejection repeats these exact
        // arguments (including revision/cursor); never retry an accepted mutation.
        let delay = if read {
            read_retry::from_output(&output, deadline).map(|retry| retry.delay)
        } else {
            None
        };
        if let Some(delay) = delay
            && Instant::now() + delay < deadline
        {
            std::thread::sleep(delay);
            continue;
        }
        break output;
    };
    if !output.status.success() {
        let scope = (
            root.canonicalize()?,
            data.canonicalize()?,
            collection.into(),
        );
        let service = FIXTURES
            .get()
            .and_then(|fixtures| fixtures.lock().ok()?.get(&scope)?.upgrade());
        if let Some(service) = service {
            use std::io::Read;
            if let Ok(file) = std::fs::File::open(service.owner.path().join("stderr")) {
                let mut text = String::new();
                if file.take(16384).read_to_string(&mut text).is_ok() {
                    eprintln!("native fixture child diagnostic: {text}");
                }
            }
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            for method in [
                Method::Resources,
                Method::Workers {
                    projects: vec![service.project.binding],
                },
            ] {
                let observation =
                    runtime.block_on(airk_cli::service_runtime::request(&service.control, method));
                if let Ok(observation) = observation {
                    eprintln!(
                        "native fixture failure observation: {}",
                        serde_json::to_string(&observation)?
                    );
                }
            }
        }
    }
    anyhow::ensure!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    if args == ["index"] {
        let scope = (
            root.canonicalize()?,
            data.canonicalize()?,
            collection.into(),
        );
        let service = FIXTURES
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .get(&scope)
            .and_then(Weak::upgrade)
            .unwrap();
        let job = service.wait_outcome_until(
            serde_json::from_value(value["job"]["id"].clone())?,
            deadline,
        );
        anyhow::ensure!(
            matches!(job.outcome, Some(JobOutcome::Succeeded { .. })),
            "native index failed: {job:?}"
        );
        service.settle_reviewed_index(root, data, deadline)?;
    }
    if args.first() != Some(&"tools") && value.get("content").is_some() {
        anyhow::ensure!(value["isError"] != true, "{value}");
        return Ok(serde_json::from_str(
            value["content"][0]["text"].as_str().unwrap(),
        )?);
    }
    Ok(value)
}

pub fn configure_cli(
    service: &Service,
    root: &Path,
    data: &Path,
    collection: &str,
    draft: serde_json::Value,
) -> anyhow::Result<JobRecord> {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(&serde_json::to_vec(&draft)?)?;
    let output = command(root, data, collection)
        .arg("configure")
        .arg("--file")
        .arg(file.path())
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    Ok(service.wait_outcome(serde_json::from_value(value["job"]["id"].clone())?))
}

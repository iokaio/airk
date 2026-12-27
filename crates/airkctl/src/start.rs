// SPDX-License-Identifier: Apache-2.0
//! `airk service start` (split step 3b.1d; `docs/split/contracts.md`
//! §3.10.2 and §5.7): start the install record's verified `airk` image as the
//! private `service-detached` role, admitted by an owner-private single-use
//! start request, and wait for its `Health` as the service's own on-demand
//! start does.
use crate::contract::{ErrorLine, ExitClass};
use airk_core::{
    identity::Incarnation,
    install_record::{
        MAX_START_REQUEST_LIFETIME_MS, START_REQUEST_SCHEMA, StartMode, StartRequest, canonical,
    },
    service::ControlResponse,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::Instant;

/// How long the started service has to answer `Health`.
pub const READINESS: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// The outcome of a start: the service's `Health`, and whether this call
/// started it.
pub struct Started {
    pub health: ControlResponse,
    pub started: bool,
    pub starter_job_may_stop_service: bool,
}

pub(crate) fn write_job_advisory(needed: bool, output: &mut dyn std::io::Write) {
    if needed {
        airk_process::detached::write_service_job_advisory(output);
    }
}

pub(crate) struct StartFolders<'a>(Vec<(&'static str, &'a Path)>);

impl<'a> StartFolders<'a> {
    pub(crate) fn observe(
        locations: &'a airk_core::install_record::Locations,
        control: &Path,
    ) -> Self {
        let installed_state = Path::new(&locations.state);
        if control != installed_state
            && !control.canonicalize().is_ok_and(|selected| {
                installed_state
                    .canonicalize()
                    .is_ok_and(|actual| selected == actual)
            })
        {
            return Self(Vec::new());
        }
        Self(
            [
                ("cache", locations.cache.as_str()),
                ("logs", locations.logs.as_str()),
            ]
            .into_iter()
            .map(|(role, path)| (role, Path::new(path)))
            .filter(|(_, path)| {
                std::fs::symlink_metadata(path)
                    .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            })
            .collect(),
        )
    }

    pub(crate) fn report(self, started: bool, output: &mut dyn std::io::Write) {
        if started {
            for (role, path) in self.0 {
                if let Ok(root) = airk_process::directory::OpenedDirectory::open(path)
                    && airk_ipc::endpoint::require_private_directory_handle(root.as_file()).is_ok()
                {
                    let _ = writeln!(
                        output,
                        "AIRK recreated the missing {role} folder: {}",
                        path.display()
                    );
                }
            }
        }
    }
}

fn failed(message: impl Into<String>) -> ErrorLine {
    ErrorLine::new(
        ExitClass::ServiceMissing,
        "service_start_failed",
        false,
        &message.into(),
    )
}

/// Add why an unfinished setup refuses a start, and what to do. The service has no
/// terminal, so its client reads the reason from this user's install pointer folder.
/// `control` limits it to the installation that the client starts.
pub(crate) fn with_unfinished_setup(
    message: &str,
    pointer: Option<&Path>,
    control: Option<&Path>,
) -> Option<String> {
    let refusal = airk_ipc::install_reader::start_refusal(pointer?, control)?;
    Some(format!("{}. {refusal}", message.trim_end_matches('.')))
}

/// The service ended before it was ready.
fn exited(status: &str, mode: StartMode, pointer: Option<&Path>, control: &Path) -> ErrorLine {
    let ended = format!("the AIRK service exited ({status}) before it was ready");
    failed(
        with_unfinished_setup(&ended, pointer, Some(control)).unwrap_or_else(|| match mode {
            StartMode::Automatic => {
                format!("{ended}; if it was stopped explicitly, run `airk service start`")
            }
            StartMode::Explicit => ended,
        }),
    )
}

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

async fn health(
    control: &Path,
    version: &str,
    deadline: Option<Instant>,
) -> Result<Option<ControlResponse>, ErrorLine> {
    let result = airk_ipc::control::startup_health(control, version, deadline).await;
    health_reply(result, deadline.is_some())
}

fn health_reply(
    result: anyhow::Result<ControlResponse>,
    retry_read_timeout: bool,
) -> Result<Option<ControlResponse>, ErrorLine> {
    match result {
        Ok(response @ ControlResponse::Health { .. }) => Ok(Some(response)),
        Ok(other) => Err(crate::service::refusal(&other)),
        Err(error)
            if retry_read_timeout
                && error
                    .downcast_ref::<airk_ipc::endpoint::FrameReadTimeout>()
                    .is_some() =>
        {
            Ok(None)
        }
        Err(error) => {
            let line = crate::service::request_error(error);
            if line.class == ExitClass::ServiceMissing {
                Ok(None)
            } else {
                Err(line)
            }
        }
    }
}

async fn wait_for_health<F, Fut>(
    deadline: Instant,
    mut probe: F,
    mut check_child: impl FnMut() -> Result<(), ErrorLine>,
) -> Result<Option<ControlResponse>, ErrorLine>
where
    F: FnMut(Instant) -> Fut,
    Fut: std::future::Future<Output = Result<Option<ControlResponse>, ErrorLine>>,
{
    loop {
        check_child()?;
        if Instant::now() >= deadline {
            return Ok(None);
        }
        if let Some(health) = probe(deadline).await? {
            return Ok((Instant::now() < deadline).then_some(health));
        }
        let now = Instant::now();
        if now < deadline {
            tokio::time::sleep_until(deadline.min(now + POLL)).await;
        }
    }
}

/// Write the owner-private start request (`<control>/start/<nonce>.json`)
/// through a temporary name so the role never reads a partial file.
fn write_request(
    control: &Path,
    nonce: Incarnation,
    now: u64,
    mode: StartMode,
) -> Result<PathBuf, ErrorLine> {
    let folder = control.join("start");
    airk_ipc::endpoint::prepare_root(control)
        .and_then(|()| airk_ipc::endpoint::prepare_root(&folder))
        .map_err(|error| failed(format!("start request folder: {error:#}")))?;
    let request = StartRequest {
        schema: START_REQUEST_SCHEMA.into(),
        nonce,
        mode,
        created_unix_ms: now,
        expires_unix_ms: now + MAX_START_REQUEST_LIFETIME_MS,
    };
    let path = folder.join(format!("{nonce}.json"));
    let temporary = folder.join(format!("{nonce}.json.writing"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options.open(&temporary).and_then(|mut file| {
        use std::io::Write;
        file.write_all(&canonical(&request))?;
        file.sync_all()
    });
    written
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            failed(format!("start request: {error}"))
        })?;
    Ok(path)
}

/// A started `airk` the caller can observe and, on failure, stop.
struct Launched {
    #[cfg(windows)]
    child: airk_process::detached::DetachedChild,
    #[cfg(target_os = "macos")]
    child: airk_process::own_identity::ServiceChild,
    #[cfg(all(unix, not(target_os = "macos")))]
    child: std::process::Child,
}

impl Launched {
    fn starter_job_may_stop_service(&self, health: &ControlResponse) -> bool {
        #[cfg(windows)]
        {
            matches!(health, ControlResponse::Health { observation } if observation.process_id == self.child.id())
                && self.child.starter_job_may_stop_service()
        }
        #[cfg(unix)]
        {
            let _ = health;
            false
        }
    }

    fn exited(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.to_string()),
            Ok(None) => None,
            Err(error) => Some(error.to_string()),
        }
    }
    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
thread_local! {
    static STARTER_JOB_FIXTURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run the native service launch under the job owned by the private test launcher.
/// Other runtime fixtures retain their contained launch and redirected output.
#[cfg(all(
    windows,
    debug_assertions,
    feature = "test-i4-fixture",
    feature = "test-support"
))]
pub fn with_starter_job_fixture<R>(control: &Path, run: impl FnOnce() -> R) -> anyhow::Result<R> {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            STARTER_JOB_FIXTURE.set(self.0);
        }
    }

    crate::install::with_runtime_fixture(control, || {
        let inherited = std::env::var_os(airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV)
            .ok_or_else(|| anyhow::anyhow!("starter job fixture requires a private child root"))?;
        let inherited = airk_process::user_folders::checked_runtime_fixture_root(
            Path::new(&inherited),
            control,
        )?;
        anyhow::ensure!(
            inherited == crate::install::runtime_fixture_root(control)?,
            "starter job fixture child root does not match the bound runtime",
        );
        let _restore = Restore(STARTER_JOB_FIXTURE.replace(true));
        Ok(run())
    })?
}

/// Start `airk` detached as the private role; it inherits no handles and no
/// terminal (`airk_process::detached`, U84).
fn launch(
    airk: &Path,
    control: &Path,
    nonce: Incarnation,
    portable: bool,
) -> Result<Launched, ErrorLine> {
    let mut arguments: Vec<std::ffi::OsString> = vec![
        "__airk_role".into(),
        "service-detached".into(),
        "--runtime-dir".into(),
        control.into(),
        "--start-request".into(),
        nonce.to_string().into(),
    ];
    if portable {
        arguments.push("--portable".into());
    }
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let child = if STARTER_JOB_FIXTURE.get() {
        airk_process::detached::spawn_detached_service(airk, &arguments)
    } else if portable {
        let directory = airk_process::detached::service_working_directory()
            .map_err(|error| failed(format!("service working directory: {error}")))?;
        airk_process::detached::spawn_detached_at(airk, &arguments, Some(&directory))
    } else {
        let root = crate::install::runtime_fixture_root(control)
            .map_err(|error| failed(format!("{error:#}")))?;
        let mut arguments = arguments;
        if airk_ipc::portable_fixture::selected().is_some() {
            arguments.extend(["--fixture-i4-root".into(), root.as_os_str().into()]);
        }
        airk_process::detached::spawn_detached_in_runtime_fixture(airk, &arguments, &root)
    };
    #[cfg(all(windows, not(all(debug_assertions, feature = "test-i4-fixture"))))]
    let child = airk_process::detached::spawn_detached_service(airk, &arguments);
    #[cfg(unix)]
    let child = {
        let directory = airk_process::detached::service_working_directory()
            .map_err(|error| failed(format!("service working directory: {error}")))?;
        // macOS asks for folder access in the name of the responsible app. The
        // installed service answers for itself, whoever starts it.
        #[cfg(target_os = "macos")]
        if !portable {
            return airk_process::own_identity::spawn_service(airk, &arguments, &directory)
                .map(|(child, _)| Launched { child })
                .map_err(|error| failed(format!("{}: {error}", airk.display())));
        }
        let mut command = std::process::Command::new(airk);
        command
            .current_dir(directory)
            .args(&arguments)
            .env_remove(airk_process::own_identity::VARIABLE)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        airk_process::detached::new_session(&mut command);
        airk_process::child_group::require_waitable_children()
            .and_then(|()| airk_process::detached::without_error_dialogs(|| command.spawn()))
    };
    child
        .map(|child| Launched {
            #[cfg(target_os = "macos")]
            child: child.into(),
            #[cfg(not(target_os = "macos"))]
            child,
        })
        .map_err(|error| failed(format!("{}: {error}", airk.display())))
}

/// Start the service owning `control` from the verified `airk` image, or
/// return the running service's `Health` (an explicit start, which clears a
/// saved Stop).
pub fn start(airk: &Path, control: &Path, version: &str) -> Result<Started, ErrorLine> {
    start_with(airk, control, version, StartMode::Explicit)
}

/// As [`start`] with the start mode: an automatic start (a command that
/// needs the service, contracts §3.2) honors a saved explicit Stop.
pub fn start_with(
    airk: &Path,
    control: &Path,
    version: &str,
    mode: StartMode,
) -> Result<Started, ErrorLine> {
    start_target(airk, control, version, mode, None)
}

pub(crate) fn start_portable(
    package: &airk_ipc::portable::Package,
    version: &str,
) -> Result<Started, ErrorLine> {
    check_managed_for_portable()?;
    package
        .prepare_storage()
        .map_err(|error| failed(format!("{error:#}")))?;
    let _transition = package
        .lock_transition()
        .map_err(|error| failed(format!("{error:#}")))?;
    let outcome = start_target(
        package.service(),
        &package.control(),
        version,
        StartMode::Explicit,
        Some(package),
    );
    if outcome.is_err() {
        check_managed_for_portable()?;
    }
    outcome
}

/// A verified managed installation is used only to observe its own endpoint.
fn check_managed_for_portable() -> Result<(), ErrorLine> {
    let crate::install::Discovery::Verified(installation) = crate::install::discover() else {
        return Ok(());
    };
    let runtime = crate::service::request_runtime()?;
    match runtime.block_on(airk_ipc::portable::managed_service_conflict(&installation)) {
        Some(message) => Err(portable_conflict(&message)),
        None => Ok(()),
    }
}

fn portable_conflict(message: &str) -> ErrorLine {
    ErrorLine::new(
        ExitClass::IncompatiblePair,
        crate::portable::SERVICE_CONFLICT,
        false,
        message,
    )
}

async fn matching_health(
    control: &Path,
    version: &str,
    deadline: Option<Instant>,
    portable: Option<&airk_ipc::portable::Package>,
) -> Result<Option<ControlResponse>, ErrorLine> {
    let response = if portable.is_some() {
        health_reply(
            airk_ipc::control::observe_health(control, version, deadline).await,
            deadline.is_some(),
        )?
    } else {
        health(control, version, deadline).await?
    };
    if let (Some(package), Some(ControlResponse::Health { observation })) = (portable, &response)
        && package.service_digest().to_string() != observation.executable_sha256
    {
        return Err(portable_conflict(
            "The package control endpoint belongs to another AIRK image.",
        ));
    }
    Ok(response)
}

fn start_target(
    airk: &Path,
    control: &Path,
    version: &str,
    mode: StartMode,
    portable: Option<&airk_ipc::portable::Package>,
) -> Result<Started, ErrorLine> {
    let runtime = crate::service::request_runtime()?;
    // A preflight read timeout is a failure and never permits launch.
    if let Some(health) = runtime.block_on(matching_health(control, version, None, portable))? {
        return Ok(Started {
            health,
            started: false,
            starter_job_may_stop_service: false,
        });
    }
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|error| failed(format!("start nonce: {error}")))?;
    let nonce = Incarnation::from_bytes(nonce);
    let request = write_request(control, nonce, now_unix_ms(), mode)?;
    let mut launched = match launch(airk, control, nonce, portable.is_some()) {
        Ok(launched) => launched,
        Err(line) => {
            let _ = std::fs::remove_file(&request);
            return Err(line);
        }
    };
    let deadline = Instant::now() + READINESS;
    let outcome = runtime.block_on(wait_for_health(
        deadline,
        |until| matching_health(control, version, Some(until), portable),
        || {
            if let Some(status) = launched.exited() {
                let pointer = portable
                    .is_none()
                    .then(|| crate::install::pointer_path().ok())
                    .flatten();
                return Err(exited(&status, mode, pointer.as_deref(), control));
            }
            Ok(())
        },
    ));
    if matches!(outcome, Ok(None)) {
        launched.stop();
    }
    // The role consumes the request; one that is still present was never used.
    let _ = std::fs::remove_file(&request);
    outcome?
        .map(|health| Started {
            starter_job_may_stop_service: launched.starter_job_may_stop_service(&health),
            health,
            started: true,
        })
        .ok_or_else(|| {
            failed(format!(
                "the AIRK service did not become ready within {} seconds",
                READINESS.as_secs()
            ))
        })
}

#[cfg(test)]
mod tests;

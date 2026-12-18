// SPDX-License-Identifier: Apache-2.0
//! Setup's side effects, each a thin caller of an existing owner:
//! predecessor discovery and receipts-only retirement
//! (`runtime_install::replacement`, U13/U14), the I1 control endpoint for the
//! drain, exact-image process audits (`legacy_processes`), login registration
//! (`service_manager`), the remove-only legacy trust retirement
//! (`http_endpoint::legacy_trust` over `airk_process::cert_trust`), and the
//! installed `airk` for the start
//! (U94: one start implementation).
use super::plan::Host;
pub(crate) mod program_files;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[cfg(windows)]
pub(super) fn empty_default_parents(
    locations: &airk_core::install_record::Locations,
) -> Vec<PathBuf> {
    use airk_process::user_folders::{KnownFolder, known_folder};

    let local = || known_folder(KnownFolder::LocalAppData).ok();
    #[cfg(test)]
    let base = super::in_place_journey::home()
        .map(|home| home.join("LocalAppData"))
        .or_else(local);
    #[cfg(not(test))]
    let base = local();
    let Some(default) = base.map(|path| path.join("AIRK Service")) else {
        return Vec::new();
    };

    [
        (&locations.data, "data/indexes"),
        (&locations.cache, "cache/service"),
        (&locations.logs, "logs/service"),
    ]
    .into_iter()
    .filter_map(|(location, relative)| {
        let canonical = default.join(relative.replace('/', "\\"));
        let selected = super::display_path(Path::new(location)).replace('/', "\\");
        if !super::display_path(&canonical).eq_ignore_ascii_case(&selected) {
            return None;
        }
        let parent = canonical.parent()?;
        let _directory = airk_process::directory::OpenedDirectory::open(parent).ok()?;
        std::fs::read_dir(parent)
            .is_ok_and(|mut entries| entries.next().is_none())
            .then(|| parent.to_path_buf())
    })
    .collect()
}

/// How long a stopping service has to exit after it accepted `Shutdown`:
/// its worst stop (about 60.25 s, `service_runtime::stop_budget`) with
/// margin. Equal to `airkctl::lifecycle::EXIT`.
pub(crate) const EXIT: Duration = Duration::from_secs(90);
/// How long open sessions of the installed images have to exit by themselves.
const SESSIONS: Duration = Duration::from_secs(15);

/// Every pre-split location that a chosen location must not overlap (§9.3
/// roster, `user_paths`), both channels, both layout families, plus the
/// pre-split Inno `standalone` folder and the fixed pointer folder.
pub(crate) fn reserved_roots() -> Result<Vec<PathBuf>> {
    #[cfg(all(test, windows))]
    if let Some(pointer) = super::in_place_journey::pointer() {
        return Ok(vec![
            pointer
                .parent()
                .context("fixture pointer folder")?
                .to_path_buf(),
        ]);
    }
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        return Ok(vec![
            fixture.root().join("install-pointer"),
            fixture.recovery(),
            fixture.root().join("driver"),
            fixture.source(),
        ]);
    }
    #[cfg(all(test, unix))]
    if let Some(pointer) = super::unix_removal_journey::pointer() {
        return Ok(vec![
            pointer
                .parent()
                .context("fixture pointer folder")?
                .to_path_buf(),
        ]);
    }
    use airk_host::user_paths::{Channel, UserPaths};
    let mut roots = Vec::new();
    for channel in [Channel::Stable, Channel::Preview] {
        let historical = UserPaths::historical(channel)?;
        let discovered = airk_installer::runtime_install::discover_user_paths(channel)?;
        for paths in [historical, discovered] {
            roots.extend([
                paths.install,
                paths.launcher,
                paths.configuration,
                paths.data,
                paths.state,
                paths.cache,
                paths.logs,
            ]);
        }
    }
    for install in airk_installer::runtime_install::predecessor_install_roots()? {
        roots.extend(airk_host::user_paths::owned_install_locations(&install)?);
        roots.push(install);
    }
    if let Some(standalone) = standalone_folder()? {
        roots.push(standalone);
    }
    roots.push(
        super::files::pointer_path()?
            .parent()
            .context("install pointer folder")?
            .to_path_buf(),
    );
    roots.sort();
    roots.dedup();
    Ok(roots)
}

/// The pre-split Inno Setup folder (`installers/windows/airk.iss`).
fn standalone_folder() -> Result<Option<PathBuf>> {
    #[cfg(windows)]
    {
        Ok(Some(
            airk_process::user_folders::known_folder(
                airk_process::user_folders::KnownFolder::LocalAppData,
            )?
            .join("AIRK")
            .join("standalone"),
        ))
    }
    #[cfg(not(windows))]
    {
        Ok(None)
    }
}

/// One pre-split installation root found on this machine.
pub(crate) struct Predecessor {
    pub install: PathBuf,
    /// The read-only replacement plan, or why it could not be made.
    pub plan: Result<(bool, Value), String>,
}

fn isolated_i4() -> bool {
    #[cfg(all(test, windows))]
    let isolated = super::in_place_journey::pointer().is_some();
    #[cfg(not(all(test, windows)))]
    let isolated = false;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let isolated = isolated || airk_ipc::portable_fixture::selected().is_some();
    isolated
}

/// The pre-split installation roots that exist (both channels, both layout
/// families), each with its read-only replacement plan.
pub(crate) fn predecessors(candidate: &str, operation: &str) -> Result<Vec<Predecessor>> {
    if isolated_i4() {
        return Ok(Vec::new());
    }
    let roots = airk_installer::runtime_install::predecessor_install_roots()?;
    Ok(roots
        .into_iter()
        .filter(|root| std::fs::symlink_metadata(root).is_ok())
        .map(|install| {
            let plan = airk_installer::runtime_install::replacement_plan(
                &install,
                candidate,
                Some(operation),
                None,
            )
            .map_err(|error| format!("{error:#}"));
            Predecessor { install, plan }
        })
        .collect())
}

/// Items of the §9.3 roster this build finds but does not retire: reported,
/// never removed (U14).
pub(crate) fn unretired_items() -> Result<Vec<airk_core::install_record::Leftover>> {
    if isolated_i4() {
        return Ok(Vec::new());
    }
    super::predecessor_roster::unretired_items()
}

/// Retire one predecessor through the existing receipts-only replacement.
pub(crate) fn retire(install: &Path, candidate: &str, operation: &str) -> Result<Value> {
    ensure!(
        !isolated_i4(),
        "isolated I4 fixture refuses predecessor retirement"
    );
    airk_installer::runtime_install::replace_installation(install, candidate, Some(operation), None)
}

/// The blocker a running pre-split AIRK editor extension raises for placing
/// operations, or `None`. Such an extension sets the pre-split runtime up
/// again after setup retires it, so setup waits until it is updated or its
/// editor is closed. An incomplete observation is reported, not ignored.
pub(crate) fn old_extension_blocker(version: &str) -> Option<String> {
    if isolated_i4() {
        return None;
    }
    let audit = airk_installer::legacy_processes::audit_where(
        &super::plan::pre_split_extension_image,
        &super::plan::pre_split_extension_comm,
    );
    if !audit.complete {
        return Some(format!(
            "process_observation_incomplete: running editor extensions could not all be observed ({})",
            audit.failure.as_deref().unwrap_or("unobserved")
        ));
    }
    (!audit.matching_executable_pids.is_empty()).then(|| {
        let pids = audit
            .matching_executable_pids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "old_extension_running: VS Code (or another editor) is running an AIRK extension older than 1.8.24 (process {pids}); it would set up the old AIRK again. Update the AIRK extension to {version} or close the editor, then retry"
        )
    })
}

/// The retirement operation identity the replacement receipts record: a
/// 64-hex digest bound to this setup operation, stable across resumes.
pub(crate) fn retirement_operation(operation_id: Incarnation) -> String {
    airk_core::identity::framed_digest(b"airk/split-setup-retirement/1", &[operation_id.as_bytes()])
        .to_string()
}

fn missing(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|io| {
            matches!(
                io.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            )
        })
    })
}

/// One raw I1 exchange. Unlike `airk_ipc::control::request_once` it accepts
/// a `Health` from another split version, so an upgrade can drain the older
/// service. `None` when nothing listens.
async fn exchange(
    control: &Path,
    method: ControlMethod,
    expected_instance: Option<Incarnation>,
) -> Result<Option<ControlResponse>> {
    if std::fs::symlink_metadata(control).is_err() {
        return Ok(None);
    }
    let address = crate::local_ipc::endpoint(control, "control")?;
    let mut stream =
        match tokio::time::timeout(Duration::from_secs(5), crate::local_ipc::connect(&address))
            .await
        {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) if missing(&error) => return Ok(None),
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                bail!("service_drain_unproven: the control endpoint did not answer within 5 s")
            }
        };
    let reply_timeout = if matches!(method, ControlMethod::Health) {
        airk_ipc::control::response_budget(&method)
    } else {
        Duration::from_secs(10)
    };
    let (request_budget, response_budget) = (
        method.request_frame_budget(),
        method.response_frame_budget(),
    );
    crate::local_ipc::write_message_limited(
        &mut stream,
        &ControlRequest {
            protocol: PROTOCOL_VERSION,
            expected_instance,
            method,
        },
        Duration::from_secs(5),
        request_budget,
    )
    .await?;
    crate::local_ipc::read_message_limited(&mut stream, reply_timeout, response_budget)
        .await?
        .context("service disconnected before its control response")
        .map(Some)
}

/// A kept installation has already drained. An answering service is a
/// conflict to resolve through its owning uninstall, never a drain target.
pub(super) async fn require_no_service(control: &Path) -> Result<()> {
    ensure!(
        exchange(control, ControlMethod::Health, None)
            .await?
            .is_none(),
        "clean_break_uninstall_required: a service is still present at {}; uninstall it first",
        control.display()
    );
    Ok(())
}

/// Stop the service owning `control`, if one answers, with exact-image
/// evidence: it must be this user's service running one of `images` (the
/// SHA-256 it reports of its own executable); then `Shutdown` fenced to its
/// instance and the exit of its process. A name or PID alone never
/// authorizes anything. Returns the outcome code and detail.
pub(crate) async fn drain_service(
    control: &Path,
    images: &[Sha256Digest],
) -> Result<(&'static str, String)> {
    let Some(response) = exchange(control, ControlMethod::Health, None).await? else {
        return Ok((
            "not_running",
            format!("no service answers at {}", control.display()),
        ));
    };
    let ControlResponse::Health { observation } = response else {
        bail!(
            "service_drain_unproven: the service at {} did not answer Health",
            control.display()
        );
    };
    ensure!(
        observation.user == crate::local_ipc::current_user()?,
        "service_drain_unproven: the service at {} belongs to another user",
        control.display()
    );
    let image: Sha256Digest = observation
        .executable_sha256
        .parse()
        .context("service_drain_unproven: the service reported no executable digest")?;
    ensure!(
        images.contains(&image),
        "service_drain_unproven: the service at {} runs an image ({image}) this installation did not place; stop it with its own airk, then retry",
        control.display()
    );
    match exchange(control, ControlMethod::Shutdown, Some(observation.instance)).await? {
        Some(ControlResponse::Stopping) => {}
        // It exited between the two requests.
        None => {}
        Some(other) => bail!(
            "service_drain_refused: the service answered Shutdown with {}",
            serde_json::to_string(&other).unwrap_or_default()
        ),
    }
    let exited = airk_process::detached::wait_for_exit(observation.process_id, EXIT)
        .context("service_drain_unproven: the stopping process could not be observed")?;
    ensure!(
        exited,
        "service_drain_timeout: the AIRK service (process {}) did not exit within {} seconds",
        observation.process_id,
        EXIT.as_secs()
    );
    Ok((
        "stopped",
        format!(
            "service {} version {} (process {}, image {image}) stopped and exited",
            observation.instance, observation.version, observation.process_id
        ),
    ))
}

/// Run after exact process exclusion and while setup fences new starts.
pub(super) fn checkpoint_stopped_registry(control: &Path) -> Result<()> {
    use airk_store::service::{ServiceLease, registry::ServiceRegistry};

    if ServiceRegistry::has_live_wal(control)? {
        let lease = ServiceLease::acquire(control)
            .context("registry_checkpoint_unproven: AIRK Service still owns the registry")?;
        ServiceRegistry::recover_wal_after_stop(&lease)
            .context("registry_checkpoint_unproven: keep the registry file set and retry setup")?;
    }
    Ok(())
}

/// Wait for every process running exactly one of `images` (except this
/// process) to exit by itself; open `airk` sessions keep `airk.exe`
/// locked on Windows (§9.6.2). Nothing is terminated.
pub(super) fn finish_removal_drain<T>(
    unregister: impl FnOnce() -> Result<T>,
    observe: impl FnOnce() -> Result<String>,
) -> Result<(T, String)> {
    let registration = unregister()?;
    Ok((registration, observe()?))
}

pub(crate) fn await_sessions(images: &[PathBuf]) -> Result<String> {
    await_sessions_with_waiting_cli(images, None)
}

pub(super) fn await_sessions_with_waiting_cli(
    images: &[PathBuf],
    waiting_cli: Option<&Path>,
) -> Result<String> {
    #[cfg(all(test, windows))]
    if let Some(result) = super::in_place_journey::session_wait(images) {
        return result;
    }
    #[cfg(all(test, target_os = "macos"))]
    ensure!(
        !super::unix_removal_journey::login_image_still_open(images),
        "installation_files_in_use: the fixture login image is still running"
    );
    let own = std::process::id();
    let deadline = Instant::now() + SESSIONS;
    loop {
        let (open, incomplete) = observe_sessions(images, own, waiting_cli);
        match session_wait(&open, incomplete.as_deref(), Instant::now() >= deadline) {
            SessionWait::Done => {
                return Ok(format!("{} installed image(s) not running", images.len()));
            }
            SessionWait::Refuse(message) => bail!(message),
            SessionWait::Observe => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

fn direct_unix_parent() -> Option<u32> {
    #[cfg(unix)]
    {
        // SAFETY: getppid observes the calling process's native parent.
        u32::try_from(unsafe { libc::getppid() })
            .ok()
            .filter(|&pid| pid > 1)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn observe_sessions(
    images: &[PathBuf],
    own: u32,
    waiting_cli: Option<&Path>,
) -> (Vec<String>, Option<String>) {
    let mut open = Vec::new();
    let mut incomplete = None;
    for image in images.iter().filter(|image| image.is_file()) {
        let parent = waiting_cli
            .filter(|&cli| cli == image.as_path())
            .and_then(|_| direct_unix_parent());
        let audit = airk_installer::legacy_processes::audit(image);
        // The audit proves the exact installed client image and same user.
        // Bracket it with live parent observations so a reused PID cannot
        // exempt an unrelated client. Other matching processes still block.
        let waiting_parent = parent.filter(|&pid| direct_unix_parent() == Some(pid));
        if !audit.complete && incomplete.is_none() {
            incomplete = Some(format!(
                "processes running {} could not all be observed ({})",
                image.display(),
                audit.failure.as_deref().unwrap_or("unobserved")
            ));
        }
        open.extend(
            audit
                .matching_executable_pids
                .into_iter()
                .filter(|pid| *pid != own && Some(*pid) != waiting_parent)
                .map(|pid| format!("{} (process {pid})", image.display())),
        );
    }
    (open, incomplete)
}

#[derive(Debug, PartialEq, Eq)]
enum SessionWait {
    Done,
    Observe,
    Refuse(String),
}

/// Pure: one observation of the installed images during the drain. Done only
/// on a complete scan that finds none running; until the deadline anything
/// else is observed again (processes exit during the drain, and one that
/// exits mid-scan can leave that scan incomplete); at the deadline a running
/// image is reported first because closing it is the user's action.
fn session_wait(open: &[String], incomplete: Option<&str>, expired: bool) -> SessionWait {
    match (open.is_empty(), incomplete, expired) {
        (true, None, _) => SessionWait::Done,
        (_, _, false) => SessionWait::Observe,
        (false, _, true) => SessionWait::Refuse(format!(
            "installation_files_in_use: AIRK is still open: {}. Close any listed AIRK terminals. Wait for any listed AIRK service or sign-in process to exit, then try again. If VS Code is holding a session open, close VS Code or update the AIRK extension to version 1.8.30 or later so it can release AIRK during setup.",
            open.join(", ")
        )),
        (true, Some(detail), true) => {
            SessionWait::Refuse(format!("process_observation_incomplete: {detail}"))
        }
    }
}

/// Register login startup for the installation (`service-login` role).
/// Returns the phase, outcome and detail; a failure is recorded, not raised.
pub(crate) fn register_login(
    host: Host,
    state: &Path,
    airk: &Path,
    install_id: Incarnation,
    operation: Option<&Path>,
) -> (airk_core::install_record::SetupPhase, &'static str, String) {
    use airk_core::install_record::SetupPhase;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if airk_ipc::portable_fixture::selected().is_some() {
        return (
            SetupPhase::LoginFailed,
            "login_failed",
            "portable I4 fixture refuses login startup".into(),
        );
    }
    #[cfg(all(test, windows))]
    let test_login = super::in_place_journey::mac_login();
    #[cfg(not(all(test, windows)))]
    let test_login = None;
    if host == Host::Macos || test_login.is_some() {
        let login = test_login
            .map(Ok)
            .unwrap_or_else(|| super::mac_login::apply(airk, install_id, "register", operation));
        return match login {
            Ok(airk_installer::service_manager::MacLoginState::Enabled) => (
                SetupPhase::LoginRegistered,
                "registered",
                airk.display().to_string(),
            ),
            Ok(airk_installer::service_manager::MacLoginState::RequiresApproval) => (
                SetupPhase::LoginFailed,
                "login_consent_required",
                "Approve AIRK in System Settings Login Items, then resume the original setup"
                    .into(),
            ),
            Ok(state) => (
                SetupPhase::LoginFailed,
                "login_failed",
                format!("SMAppService registration is {state:?}"),
            ),
            Err(error) => (
                SetupPhase::LoginFailed,
                "login_failed",
                format!("{error:#}"),
            ),
        };
    }
    let result = (|| -> Result<(&'static str, Option<String>)> {
        let manager = airk_installer::service_manager::ServiceManager::for_installation(
            state,
            airk,
            &install_id.to_string(),
        )?;
        if manager.owned_registration_exists()? {
            return Ok(("already_registered", None));
        }
        // An OS entry with this installation's name but no ownership records
        // is replaced only when proven to be AIRK's own login entry for this
        // program image (any former install id); anything else is refused.
        let replaced = manager.replace_orphaned_split_login()?;
        let registered = manager.register();
        match &replaced {
            Some(old) => registered.with_context(|| {
                format!("after removing the orphaned login entry of former install id {old}")
            })?,
            None => registered?,
        };
        Ok(match replaced {
            Some(old) => ("replaced_orphaned", Some(old)),
            None => ("registered", None),
        })
    })();
    match result {
        Ok((outcome, replaced)) => (
            SetupPhase::LoginRegistered,
            outcome,
            match replaced {
                Some(old) => format!(
                    "{}; replaced the orphaned login entry of former install id {old}",
                    airk.display()
                ),
                None => airk.display().to_string(),
            },
        ),
        Err(error) => (
            SetupPhase::LoginFailed,
            "login_failed",
            format!("{error:#}"),
        ),
    }
}

/// Remove the installation's own login registration; `Err` leaves it.
pub(crate) fn unregister_login(
    host: Host,
    state: &Path,
    airk: &Path,
    install_id: Incarnation,
    operation: Option<&Path>,
) -> Result<&'static str> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    ensure!(
        airk_ipc::portable_fixture::selected().is_none(),
        "portable I4 fixture refuses login startup"
    );
    if host == Host::Macos {
        use airk_installer::service_manager::MacLoginState::{NotFound, NotRegistered};
        if matches!(
            super::mac_login::apply(airk, install_id, "status", operation)?,
            NotRegistered | NotFound
        ) {
            return Ok("absent");
        }
        return match super::mac_login::apply(airk, install_id, "unregister", operation)? {
            NotRegistered | NotFound => Ok("removed"),
            state => bail!("login_startup_failed: SMAppService remains {state:?}"),
        };
    }
    let manager = airk_installer::service_manager::ServiceManager::for_installation(
        state,
        airk,
        &install_id.to_string(),
    )?;
    if !manager.owned_registration_exists()? {
        return Ok("absent");
    }
    manager.uninstall()?;
    Ok("removed")
}

/// Local trust plan C: remove the CA an HTTPS build's setup installed in
/// this user's trust store (exactly the one its receipt names, by DER
/// SHA-256), then delete its TLS files. Returns the receipt detail and what
/// was left for review.
pub(crate) fn retire_legacy_trust(state: &Path) -> Result<(String, Vec<String>)> {
    let report = airk_endpoint::http_endpoint::legacy_trust::retire(state)?;
    Ok((report.summary(), report.residue))
}

/// Start the installed service through the installed `airk` (U94).
/// Returns the `Health` line it printed.
pub(crate) fn start(airkctl: &Path) -> Result<String> {
    #[cfg(all(test, windows))]
    if let Some(result) = super::in_place_journey::start(airkctl) {
        return result;
    }
    let output = std::process::Command::new(airkctl)
        .args(["--output", "json", "service", "start"])
        .stdin(std::process::Stdio::null())
        .output()
        .with_context(|| format!("service_start_failed: {}", airkctl.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if output.status.success() {
        return Ok(stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message = stderr
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line).ok())
        .and_then(|line| line["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| stderr.trim().to_owned());
    bail!("service_not_healthy: {message}")
}

/// Delete one chosen location's contents (`purge`): never a folder that
/// contains the program folder or the pointer folder. `keep` names direct
/// entries to leave (the state folder keeps its `setup` receipts).
#[cfg(test)]
pub(crate) fn purge(location: &Path, protected: &[PathBuf], keep: &[&str]) -> Result<usize> {
    if std::fs::symlink_metadata(location).is_err() {
        return Ok(0);
    }
    let held = airk_process::directory::OpenedDirectory::open(location)?;
    purge_held(&held, location, protected, keep)
}

pub(crate) fn purge_held(
    held: &airk_process::directory::OpenedDirectory,
    location: &Path,
    protected: &[PathBuf],
    keep: &[&str],
) -> Result<usize> {
    for other in protected {
        ensure!(
            !other.starts_with(location),
            "purge_refused: {} contains {}",
            location.display(),
            other.display()
        );
    }
    // Preserve the transaction's pinned root for interruption recovery and
    // settlement. The state root also keeps its setup receipts.
    #[cfg(unix)]
    {
        let removed = rooted_purge::purge(held.as_file(), keep)?;
        held.sync_all()?;
        Ok(removed)
    }
    #[cfg(windows)]
    {
        airk_store::purge_opened_directory_contents(held.as_file(), keep)
    }
}

#[cfg(unix)]
pub(super) mod rooted_purge;

#[cfg(test)]
mod session_wait_tests {
    use super::{SessionWait, finish_removal_drain, session_wait};

    #[test]
    fn resumed_mac_removal_unregisters_the_owned_login_job_before_waiting() {
        use std::cell::Cell;
        let registered = Cell::new(true);
        let result = finish_removal_drain(
            || {
                assert!(registered.replace(false));
                Ok("unregistered")
            },
            || {
                anyhow::ensure!(!registered.get(), "installed login image is still running");
                Ok("installed image is no longer running".into())
            },
        );
        assert_eq!(
            result.unwrap(),
            (
                "unregistered",
                "installed image is no longer running".into()
            ),
        );
    }

    #[test]
    fn waiting_for_a_terminal_still_refuses_after_unregistering_login() {
        let result = finish_removal_drain(
            || Ok("unregistered"),
            || anyhow::bail!("another installed terminal is still running"),
        );
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("another installed terminal")
        );
    }

    #[test]
    fn an_incomplete_scan_is_observed_again_until_the_deadline() {
        let open = vec!["airk.exe (process 7)".to_string()];
        assert_eq!(session_wait(&[], None, false), SessionWait::Done);
        assert_eq!(session_wait(&[], None, true), SessionWait::Done);
        assert_eq!(
            session_wait(&[], Some("unobserved"), false),
            SessionWait::Observe
        );
        assert_eq!(session_wait(&open, None, false), SessionWait::Observe);
        assert_eq!(
            session_wait(&open, Some("unobserved"), false),
            SessionWait::Observe
        );
        let SessionWait::Refuse(message) = session_wait(&[], Some("unobserved"), true) else {
            panic!("an incomplete scan at the deadline is refused");
        };
        assert!(
            message.starts_with("process_observation_incomplete: unobserved"),
            "{message}"
        );
        for incomplete in [None, Some("unobserved")] {
            let SessionWait::Refuse(message) = session_wait(&open, incomplete, true) else {
                panic!("a running image at the deadline is refused");
            };
            assert!(
                message.starts_with(
                    "installation_files_in_use: AIRK is still open: airk.exe (process 7)."
                ),
                "{message}"
            );
            let close = message.find("Close any listed AIRK terminals").unwrap();
            let extension = message.find("1.8.30").unwrap();
            assert!(close < extension, "{message}");
        }
    }
}

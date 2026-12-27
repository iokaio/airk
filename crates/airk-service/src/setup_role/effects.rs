// SPDX-License-Identifier: Apache-2.0
//! Setup's side effects, each a thin caller of an existing owner:
//! predecessor discovery and receipts-only retirement
//! (`runtime_install::replacement`, U13/U14), the health and shutdown exchange of
//! the drain (`lifecycle`), exact-image process audits (`legacy_processes`), login registration
//! (`service_manager`), the remove-only legacy trust retirement
//! (`http_endpoint::legacy_trust` over `airk_process::cert_trust`), and the
//! installed `airk` for the start
//! (U94: one start implementation).
use super::plan::Host;
pub(super) mod lifecycle;
pub(crate) mod program_files;
use airk_core::identity::Incarnation;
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
    waiting_cli: Option<&WaitingClient>,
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

/// The installed client that started this setup and waits for it. It is the one
/// process that may keep running an installed image through the wait.
pub(super) struct WaitingClient {
    pub image: PathBuf,
    /// `airk service repair` starts the installer script, so the system shells
    /// that run it stand between the client and setup.
    pub through_installer: bool,
}

/// The installer scripts run in these, two deep.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const INSTALLER_SHELLS: [&str; 2] = ["/bin/sh", "/bin/bash"];
#[cfg(any(target_os = "linux", target_os = "macos"))]
const INSTALLER_SHELL_DEPTH: usize = 2;

/// The nearest process from `parent` upward that is not one of `shells`.
/// `link` reports a process's parent and image. Nothing a process says about
/// itself is read.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn above_shells(
    parent: u32,
    shells: &[PathBuf],
    link: impl Fn(u32) -> Option<(u32, PathBuf)>,
) -> Option<u32> {
    let mut pid = parent;
    for _ in 0..=INSTALLER_SHELL_DEPTH {
        let (above, image) = link(pid)?;
        if !shells.contains(&image) {
            return Some(pid);
        }
        pid = above;
    }
    None
}

/// The process that waits for this setup, if it is the client's to be.
fn waiting_process(client: &WaitingClient) -> Option<u32> {
    let parent = direct_unix_parent()?;
    if !client.through_installer {
        return Some(parent);
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let shells: Vec<_> = INSTALLER_SHELLS
            .iter()
            .filter_map(|shell| Path::new(shell).canonicalize().ok())
            .collect();
        above_shells(parent, &shells, |pid| {
            airk_process::unix_peer::parent_and_image(pid).ok()
        })
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// Audit between two observations of the waiting process. A process that left
/// in between is no longer above setup, so its reused ID exempts nobody.
fn audit_between<T>(
    observe: impl Fn() -> Option<u32>,
    audit: impl FnOnce() -> T,
) -> (T, Option<u32>) {
    let before = observe();
    let audit = audit();
    (audit, before.filter(|&pid| observe() == Some(pid)))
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
    waiting_cli: Option<&WaitingClient>,
) -> (Vec<String>, Option<String>) {
    let mut open = Vec::new();
    let mut incomplete = None;
    for image in images.iter().filter(|image| image.is_file()) {
        let client = waiting_cli.filter(|client| client.image == *image);
        // The audit proves the exact installed client image and same user.
        // Only the process found above this setup is left out. Other matching
        // processes still block.
        let (audit, waiting) = audit_between(
            || client.and_then(waiting_process),
            || airk_installer::legacy_processes::audit(image),
        );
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
                .filter(|pid| *pid != own && Some(*pid) != waiting)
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

/// Remove any earlier orphaned `airk-service-<32hex>` split-login entry whose
/// exact command points to this installation's `airk` image or a provably
/// deleted AIRK image on a connected, readable drive/parent. Used during fresh
/// installs even when `login_startup` is off so leftover tasks/units from a
/// manually deleted installation are cleaned up.
pub(crate) fn clean_orphaned_split_logins(
    host: Host,
    state: &Path,
    airk: &Path,
    install_id: Incarnation,
) -> Result<airk_installer::service_manager::OrphanLoginCleanup> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if airk_ipc::portable_fixture::selected().is_some() {
        return Ok(airk_installer::service_manager::OrphanLoginCleanup::default());
    }
    if host == Host::Macos {
        return Ok(airk_installer::service_manager::OrphanLoginCleanup::default());
    }
    let manager = airk_installer::service_manager::ServiceManager::for_installation(
        state,
        airk,
        &install_id.to_string(),
    )?;
    manager.clean_orphaned_split_logins()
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

fn login_manager(
    state: &Path,
    airk: &Path,
    install_id: Incarnation,
) -> Result<airk_installer::service_manager::ServiceManager> {
    airk_installer::service_manager::ServiceManager::for_installation(
        state,
        airk,
        &install_id.to_string(),
    )
}

/// Record the sign-in startup of the installation `prior` that `next` replaces.
pub(crate) fn observe_login(
    next: &airk_core::install_record::InstallRecord,
    prior: &airk_core::install_record::InstallRecord,
) -> Result<()> {
    let airk = |record: &airk_core::install_record::InstallRecord| {
        super::plan::program_file(
            Path::new(&record.locations.program),
            &record.executables.airk.path,
        )
    };
    login_manager(
        Path::new(&next.locations.state),
        &airk(next),
        next.install_id,
    )?
    .observe_login(Path::new(&prior.locations.state), &airk(prior))
}

/// Finish a recorded sign-in choice; `keep: false` turns sign-in startup off
/// instead. The caller saves the result, then clears the record.
pub(crate) fn settle_login(
    state: &Path,
    airk: &Path,
    install_id: Incarnation,
    keep: bool,
) -> Result<Option<airk_installer::service_manager::CarriedLogin>> {
    let manager = login_manager(state, airk, install_id)?;
    if keep {
        manager.settle_login()
    } else {
        manager.withdraw_carried_login()
    }
}

/// Clear the record of a settled sign-in choice; `Err` leaves the file.
pub(crate) fn forget_login(state: &Path, install_id: Incarnation) -> Result<()> {
    airk_installer::service_manager::forget_login_choice(state, &install_id.to_string())
}

/// Register an entry that is on again, for its changed definition. An entry
/// that is off, or that the person turned off in System Settings, stays off.
pub(crate) fn renew_mac_login(
    airk: &Path,
    install_id: Incarnation,
    operation: &Path,
) -> Result<bool> {
    renew_enabled(|action| super::mac_login::apply(airk, install_id, action, Some(operation)))
}

pub(super) fn renew_enabled(
    login: impl Fn(&str) -> Result<airk_installer::service_manager::MacLoginState>,
) -> Result<bool> {
    use airk_installer::service_manager::MacLoginState::Enabled;
    if login("status")? != Enabled {
        return Ok(false);
    }
    let state = login("register")?;
    ensure!(state == Enabled, "SMAppService registration is {state:?}");
    Ok(true)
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
        let observed = if operation.is_none() {
            super::mac_login::status(install_id)?
        } else {
            super::mac_login::apply(airk, install_id, "status", operation)?
        };
        if matches!(observed, NotRegistered | NotFound) {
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

/// Whether the user stopped the service of this state and never started it
/// again. State that cannot be read answers `false`: the start itself then
/// decides, and it keeps a saved Stop too.
pub(crate) fn saved_stop(control: &Path) -> bool {
    use airk_store::service::registry::ServiceRegistry;
    ServiceRegistry::open_saved(control)
        .and_then(|registry| registry.service_explicitly_stopped())
        .unwrap_or(false)
}

pub fn automatic_start_command(mut command: std::process::Command) -> std::process::Command {
    command
        .args(["service", "start", "--unless-stopped", "--json"])
        .stdin(std::process::Stdio::null());
    command
}

/// Start the installed service through the installed `airk` (U94). The start is
/// an automatic one, so it never clears a saved Stop. A fresh installation has
/// none. Returns the `Health` line it printed.
pub(crate) fn start(airkctl: &Path) -> Result<String> {
    #[cfg(all(test, windows))]
    if let Some(result) = super::in_place_journey::start(airkctl) {
        return result;
    }
    let mut command = std::process::Command::new(airkctl);
    command.current_dir(airk_process::detached::service_working_directory()?);
    let output = automatic_start_command(command)
        .output()
        .with_context(|| format!("service_start_failed: {}", airkctl.display()))?;
    read_start_reply(&output, &mut std::io::stderr().lock())
}

fn read_start_reply(
    output: &std::process::Output,
    diagnostics: &mut dyn std::io::Write,
) -> Result<String> {
    use airk_installer::manual_start::{service_data, service_start_error};

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        let health = service_data(&stdout, "service start").context(
            "service_not_healthy: airk service start did not return its health document",
        )?;
        if airk_process::detached::read_service_job_advisory(&stderr).is_some() {
            airk_process::detached::write_service_job_advisory(diagnostics);
        }
        return Ok(health.to_string());
    }
    let message = service_start_error(&stdout, &stderr);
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
mod start_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn setup_receipt_keeps_the_native_health_document() {
        let health = json!({"status": "health", "observation": {"version": "1.9.202"}});
        let output = std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: serde_json::to_vec(&json!({
                "schema": "airk.cli/1", "ok": true, "command": "service start", "data": health
            }))
            .unwrap(),
            stderr: b"unrelated diagnostics\nairk: warning: A Windows job may stop AIRK when the program that started it closes, even with Keep running on.\r\n".to_vec(),
        };
        let mut advisory = Vec::new();
        let reported = read_start_reply(&output, &mut advisory).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&reported).unwrap(), health);
        assert_eq!(advisory, b"airk: warning: A Windows job may stop AIRK when the program that started it closes, even with Keep running on.\n");
    }
}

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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn the_waiting_command_is_the_first_process_above_the_system_shells() {
        use super::above_shells;
        use std::path::PathBuf;

        let shells = [PathBuf::from("/bin/dash"), PathBuf::from("/bin/bash")];
        // Process n runs `images[n - 1]` and its parent is n + 1.
        let walk = |images: &[&str]| {
            above_shells(1, &shells, |pid| {
                let image = images.get(pid as usize - 1)?;
                Some((pid + 1, PathBuf::from(image)))
            })
        };
        assert_eq!(walk(&["/bin/bash", "/bin/dash", "/opt/airk"]), Some(3));
        assert_eq!(walk(&["/opt/airk"]), Some(1));
        // A shell is its system image. A name alone is another program.
        assert_eq!(walk(&["/tmp/bash", "/opt/airk"]), Some(1));
        assert_eq!(walk(&["/bin/dash", "/tmp/sh", "/opt/airk"]), Some(2));
        // A third shell, a process that cannot be observed and shells without end.
        assert_eq!(
            walk(&["/bin/bash", "/bin/dash", "/bin/bash", "/opt/airk"]),
            None
        );
        assert_eq!(walk(&["/bin/bash"]), None);
        assert_eq!(walk(&["/bin/bash"; 64]), None);
    }

    #[test]
    fn a_waiting_process_that_changes_during_the_audit_exempts_nobody() {
        use super::audit_between;
        use std::cell::Cell;

        for (after, expected) in [(Some(7), Some(7)), (Some(9), None), (None, None)] {
            let seen = Cell::new(Some(7));
            let ((), waiting) = audit_between(|| seen.get(), || seen.set(after));
            assert_eq!(waiting, expected, "{after:?}");
        }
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

// SPDX-License-Identifier: Apache-2.0
//! `airk service`: start, stop, inspect and set up the AIRK service.
use super::{
    super::{
        Context, Located, Selection, VERSION, installation_of, installed_exact, private,
        service_state_for,
    },
    Answer, Catalog, Folder, JsonOutput, Native, Outcome, Scope, finish, observe, refusal, refused,
    uncertain, value,
};
use crate::{
    contract::{
        ErrorLine, ExitClass, InstallationState, STATUS_SCHEMA, ServiceState, ServiceStatus,
        reads::read_base,
        reply::{CliError, CliFailure},
    },
    install::{Discovery, Verified},
    repair::Review,
    service::ServiceControl,
};
use airk_core::{
    identity::Incarnation,
    install_record::{Locations, StartMode},
    service::{ControlMethod, ControlResponse},
    service_lifecycle::{KeepRunningChange, LifecycleAction, ServiceNeed},
    service_logs::{LogRecord, PreviousServiceExit, ScopedLogRequest},
    startup_settings::{StartupRequest, StartupSetting},
    storage_admin::{LoginStartupAction, LoginStartupStatus},
};
use clap::Subcommand;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum ServiceCommand {
    /// Start the installed service and wait until it is healthy.
    Start {
        /// Keep a saved Stop. Setup starts AIRK this way.
        #[arg(long, hide = true)]
        unless_stopped: bool,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Stop the service and wait until its process exits. Automatic starts stay off until it is started again.
    Stop {
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Stop the service, then start the installed one.
    Restart {
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Show the installation and whether the service runs. Never starts it.
    Status {
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Read the service's recent log records.
    Logs {
        /// Records to show, 1 to 32.
        #[arg(long, default_value_t = 32, value_parser = clap::value_parser!(u8).range(1..=32))]
        limit: u8,
        /// Only the records of this folder: NAME, folder:NAME or a stable ID.
        #[arg(long = "in", value_name = "FOLDER")]
        base: Option<String>,
        /// Write every retained record to this new file as JSON.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["limit", "base"])]
        export: Option<PathBuf>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Show or change when the service starts and how long it runs.
    Settings {
        /// Start the service when you sign in. An installed AIRK on Windows or macOS can change this. On Linux, only a new installation sets it, with --login-startup.
        #[arg(long, value_parser = ["on", "off"])]
        login: Option<String>,
        /// Keep the service running while nothing uses it. With off it ends after 3 minutes without use. A watched folder keeps it running, and AIRK watches every folder you add.
        #[arg(long, value_parser = ["on", "off"], conflicts_with = "login")]
        keep_running: Option<String>,
        /// Use the Agent setup JSON view.
        #[arg(long, requires = "json")]
        setup: bool,
        /// Review one Agent setup startup setting without saving it.
        #[arg(long, requires = "setup", conflicts_with = "apply")]
        preview: bool,
        /// Save the single setting named by this Agent setup review.
        #[arg(long, requires = "setup", value_name = "REQUEST-ID")]
        apply: Option<String>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Check the installed program files. With --installer, repair them with AIRK's released installer.
    Repair {
        /// The released installer of the installed version.
        #[arg(long, value_name = "FILE")]
        installer: Option<PathBuf>,
        /// The installer's SHA-256 digest on the release page. Linux requires it.
        #[arg(long, value_name = "DIGEST", requires = "installer")]
        sha256: Option<String>,
        /// Repair without questions. Any other action is refused.
        #[arg(long, requires = "installer")]
        yes: bool,
        #[command(flatten)]
        output: JsonOutput,
    },
    #[command(flatten)]
    Private(Box<private::ServiceCommand>),
}

/// The read that settles a stop or restart whose outcome is unknown.
const CHECK: &str = "airk service status";

pub(in crate::cli) fn run(cx: &mut Context, selection: Selection, command: ServiceCommand) -> u8 {
    match command {
        ServiceCommand::Start {
            unless_stopped,
            output,
        } => {
            let mode = if unless_stopped {
                StartMode::Automatic
            } else {
                StartMode::Explicit
            };
            let outcome = start(&selection, mode);
            finish(cx, "service start", output, outcome)
        }
        ServiceCommand::Stop { output } => {
            let outcome = stop(&selection, LifecycleAction::Stop);
            finish(cx, "service stop", output, outcome)
        }
        ServiceCommand::Restart { output } => {
            let outcome = stop(&selection, LifecycleAction::Restart);
            finish(cx, "service restart", output, outcome)
        }
        ServiceCommand::Status { output } => {
            let outcome = status(&selection);
            finish(cx, "service status", output, outcome)
        }
        ServiceCommand::Logs {
            limit,
            base,
            export: None,
            output,
        } => {
            let outcome = logs(&selection, usize::from(limit), base.as_deref());
            finish(cx, "service logs", output, outcome)
        }
        ServiceCommand::Logs {
            export: Some(file),
            output,
            ..
        } => {
            let outcome = export(&selection, &file);
            finish(cx, "service logs", output, outcome)
        }
        ServiceCommand::Settings {
            login,
            keep_running,
            setup,
            preview,
            apply,
            output,
        } => {
            let on = |value: Option<String>| value.map(|value| value == "on");
            let (login, keep) = (on(login), on(keep_running));
            let outcome = if setup {
                startup_request(login, keep, preview, apply).and_then(|request| {
                    observe(&selection).and_then(|native| reviewed_settings(&native, request))
                })
            } else {
                observe(&selection).and_then(|native| {
                    after_restart_if_in_use(
                        login,
                        &native,
                        |native| settings(native, login, keep),
                        |refused| replaced(&selection, refused),
                    )
                })
            };
            finish(cx, "service settings", output, outcome)
        }
        ServiceCommand::Repair {
            installer,
            sha256,
            yes,
            output,
        } => {
            let outcome = repair(&selection, installer.as_deref(), sha256.as_deref(), yes);
            finish(cx, "service repair", output, outcome)
        }
        ServiceCommand::Private(command) => private::service(cx, selection, *command),
    }
}

/// Start the record's service at `control`.
fn start_at(
    verified: &Verified,
    control: &Path,
    mode: StartMode,
    selection: &Selection,
) -> Result<(ControlResponse, String), ErrorLine> {
    let folders = crate::start::StartFolders::observe(&verified.record.locations, control);
    let started = crate::start::start_with(&verified.airk, control, VERSION, mode)?;
    selection.service.observe_start(&started);
    let mut recreated = Vec::new();
    folders.report(started.started, &mut recreated);
    Ok((
        started.health,
        String::from_utf8_lossy(&recreated).into_owned(),
    ))
}

fn running(health: &ControlResponse, recreated: String) -> Outcome {
    Answer::new(
        value(health)?,
        format!("{recreated}The AIRK service is running."),
    )
}

fn start(selection: &Selection, mode: StartMode) -> Outcome {
    let verified = installed_exact()?;
    let control = selection
        .control
        .clone()
        .unwrap_or_else(|| PathBuf::from(&verified.record.locations.state));
    let (health, recreated) = start_at(&verified, &control, mode, selection)?;
    running(&health, recreated)
}

/// Stop, and for a restart start again. Only a restart needs the installation
/// when an explicit control directory names the service.
fn stop(selection: &Selection, action: LifecycleAction) -> Outcome {
    if action == LifecycleAction::Restart {
        let restarted = restart(selection, None)?;
        return running(&restarted.health, restarted.recreated);
    }
    let control = match &selection.control {
        Some(control) => control.clone(),
        None => PathBuf::from(&installed_exact()?.record.locations.state),
    };
    let stopped = crate::lifecycle::stop(&control, VERSION, action)
        .map_err(|line| uncertain(line.into(), CHECK))?;
    stopped_answer(&stopped.accepted)
}

/// A finished restart.
struct Restarted {
    /// The installation whose program was started.
    verified: Box<Verified>,
    /// The instance that runs now.
    service: ServiceControl,
    health: ControlResponse,
    recreated: String,
}

/// Stop the running service, or only `expected` when it is given, and start
/// the installed one.
fn restart(selection: &Selection, expected: Option<Incarnation>) -> Result<Restarted, CliFailure> {
    let verified = installed_exact()?;
    let control = selection
        .control
        .clone()
        .unwrap_or_else(|| PathBuf::from(&verified.record.locations.state));
    let check = |line: ErrorLine| uncertain(line.into(), CHECK);
    let stopped =
        crate::lifecycle::stop_instance(&control, VERSION, LifecycleAction::Restart, expected)
            .map_err(check)?;
    let (health, recreated) =
        start_at(&verified, &control, StartMode::Explicit, selection).map_err(check)?;
    let instance = restarted(&health, stopped.instance)?;
    Ok(Restarted {
        verified,
        service: ServiceControl::observed(control, instance),
        health,
        recreated,
    })
}

/// Restart the instance `refused` and select the one that runs now. The
/// command's own selection stays with the stopped instance. The new one is
/// compared with the install record like any other, and every later request
/// names it, so a further replacement is refused.
fn replaced(selection: &Selection, refused: &ServiceControl) -> Result<ServiceControl, CliFailure> {
    let restarted = restart(selection, refused.instance())?;
    if selection.control.is_none() {
        let ControlResponse::Health { observation } = &restarted.health else {
            return Err(crate::service::refusal(&restarted.health).into());
        };
        crate::install::Recorded::from(*restarted.verified)
            .bind(observation)
            .ok_or_else(crate::service::record_mismatch)?;
    }
    Ok(restarted.service)
}

/// The answer of a finished stop. The portable launcher uses it too.
pub(in crate::cli) fn stopped_answer(accepted: &ControlResponse) -> Outcome {
    Answer::new(value(accepted)?, "The AIRK service has stopped.")
}

/// A restart succeeded only when another instance answers. Its identity.
fn restarted(health: &ControlResponse, stopped: Incarnation) -> Result<Incarnation, CliFailure> {
    if let ControlResponse::Health { observation } = health
        && observation.instance != stopped
    {
        return Ok(observation.instance);
    }
    Err(CliFailure::new(
        ExitClass::OutcomeUnknown,
        CliError::new(
            "lifecycle_predecessor_is_still_active",
            false,
            "The restarted service reports the stopped instance.",
        ),
    )
    .with_hint(CHECK))
}

fn status(selection: &Selection) -> Outcome {
    let discovery = crate::install::discover();
    let (installation, _) = installation_of(&discovery);
    let control = selection.control.clone().or(match &discovery {
        Discovery::Verified(verified) => Some(PathBuf::from(&verified.record.locations.state)),
        _ => None,
    });
    let status = ServiceStatus {
        schema: STATUS_SCHEMA.into(),
        installation,
        service: service_state_for(control.as_deref(), None, None)?,
    };
    Answer::new(value(&status)?, status_text(&status))
}

pub(super) fn status_text(status: &ServiceStatus) -> String {
    let installation = match status.installation.state {
        InstallationState::Complete => "complete",
        InstallationState::Incomplete => "incomplete",
        InstallationState::NotFound => "not found",
        InstallationState::Unverified => "unverified",
    };
    let service = match &status.service {
        ServiceState::Unknown => "unknown (no installation was found)".to_owned(),
        ServiceState::NotRunning => "not running".to_owned(),
        ServiceState::Incompatible { code } => format!("incompatible ({code})"),
        ServiceState::Running {
            health,
            explicitly_stopped,
            pending_lifecycle,
        } => format!(
            "running (instance {}, version {})\nSaved stop: {}\nPending lifecycle: {}",
            health["instance"].as_str().unwrap_or_default(),
            health["version"].as_str().unwrap_or_default(),
            if *explicitly_stopped { "yes" } else { "no" },
            match pending_lifecycle {
                Some(record) => format!(
                    "{} {}",
                    record["request"]["action"].as_str().unwrap_or_default(),
                    record["phase"].as_str().unwrap_or_default()
                ),
                None => "none".to_owned(),
            }
        ),
    };
    let mut text = format!("Installation: {installation}\nService: {service}\n");
    if let ServiceState::Running { health, .. } = &status.service
        && let Ok(previous) =
            serde_json::from_value::<PreviousServiceExit>(health["previous_exit"].clone())
    {
        text.push_str(&format!("{previous}\n"));
    }
    text
}

fn logs_unavailable(error: &anyhow::Error) -> CliFailure {
    refused("diagnostic_logs_unavailable", &format!("{error:#}"))
}

/// The control directory and, when it is the installation's, the record's
/// locations, which name the log folder.
fn log_place(selection: &Selection) -> Result<(PathBuf, Option<Locations>), CliFailure> {
    Ok(match &selection.control {
        Some(control) => (
            control.clone(),
            match crate::install::discover() {
                Discovery::Verified(verified) => Some(verified.record.locations),
                _ => None,
            },
        ),
        None => {
            let locations = installed_exact()?.record.locations;
            (PathBuf::from(&locations.state), Some(locations))
        }
    })
}

fn log_text(records: &[LogRecord], tail_truncated: bool) -> String {
    let mut text = String::new();
    for record in records {
        text.push_str(&format!(
            "{} {:?} count={}",
            record.observed_unix_ms, record.kind, record.count
        ));
        for (name, value) in [
            ("project", record.project.map(|id| id.to_string())),
            ("job", record.job.map(|id| id.to_string())),
            ("code", record.code.clone()),
            ("message", record.message.clone()),
        ] {
            if let Some(value) = value {
                text.push_str(&format!(" {name}={value}"));
            }
        }
        text.push('\n');
    }
    if records.is_empty() {
        text.push_str("No log records.\n");
    }
    if tail_truncated {
        text.push_str("Older records are not shown.\n");
    }
    text
}

/// Recent records from the running service, or from the local files when it is
/// down. With a folder, only the service can choose the records.
fn logs(selection: &Selection, limit: usize, base: Option<&str>) -> Outcome {
    if let Some(base) = base {
        let base = read_base(base)?;
        let native = observe(selection)?;
        let library = Catalog::read(&native)?;
        let Scope::Folder(folder) = library.scope(&base)? else {
            return Err(CliFailure::usage(
                "folder_required",
                "Logs are read for one folder at a time.",
            )
            .with_hint("airk service logs --in folder:<name>"));
        };
        return folder_logs(&native, &library.entry(folder), limit);
    }
    let (control, installation) = log_place(selection)?;
    let page = match crate::service::request(&control, ControlMethod::Logs { limit }, VERSION) {
        Ok(ControlResponse::Logs { page }) => page,
        Err(line) if line.class == ExitClass::ServiceMissing => {
            crate::logs::locate(&control, installation.as_ref())
                .and_then(|rings| crate::logs::recent(&control, &rings, limit))
                .map_err(|error| logs_unavailable(&error))?
        }
        Ok(other) => return Err(refusal(&other)),
        Err(line) => return Err(line.into()),
    };
    Answer::new(value(&page)?, log_text(&page.records, page.tail_truncated))
}

fn folder_logs(native: &dyn Native, folder: &Folder, limit: usize) -> Outcome {
    let response = native.ask(ControlMethod::ScopedLogs {
        request: ScopedLogRequest {
            project: folder.binding,
            limit,
        },
    })?;
    let ControlResponse::ScopedLogs { page } = &response else {
        return Err(refusal(&response));
    };
    Answer::new(value(page)?, log_text(&page.records, page.tail_truncated))
}

/// Write the whole retained log to a new file. The service need not run.
fn export(selection: &Selection, file: &Path) -> Outcome {
    let (control, installation) = log_place(selection)?;
    let bytes = crate::logs::locate(&control, installation.as_ref())
        .and_then(|rings| crate::logs::export(&control, &rings))
        .and_then(|page| write_new(file, &page))
        .map_err(|error| logs_unavailable(&error))?;
    Answer::new(
        json!({"path": file.display().to_string(), "bytes": bytes}),
        format!("Wrote {bytes} bytes to {}.", file.display()),
    )
}

/// A new file written through a temporary sibling and never replacing one.
fn write_new(path: &Path, page: &impl serde::Serialize) -> anyhow::Result<u64> {
    use anyhow::Context as _;
    let path = std::path::absolute(path)?;
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().context("the file needs a folder")?)?;
    serde_json::to_writer(file.as_file_mut(), page)?;
    file.as_file().sync_all()?;
    let bytes = file.as_file().metadata()?.len();
    file.persist_noclobber(&path)?;
    Ok(bytes)
}

fn startup_request(
    login: Option<bool>,
    keep: Option<bool>,
    preview: bool,
    apply: Option<String>,
) -> Result<StartupRequest, CliFailure> {
    let setting = login
        .map(|to| (StartupSetting::Login, to))
        .or_else(|| keep.map(|to| (StartupSetting::KeepRunning, to)));
    match (setting, preview, apply) {
        (None, false, None) => Ok(StartupRequest::Status {}),
        (Some((setting, to)), true, None) => Ok(StartupRequest::Preview { setting, to }),
        (Some((setting, to)), false, Some(request_id)) => Ok(StartupRequest::Apply {
            setting,
            to,
            request_id,
        }),
        _ => Err(CliFailure::usage(
            "review_required",
            "Choose one startup setting and use --preview or --apply with its review ID.",
        )),
    }
}

fn reviewed_settings(native: &dyn Native, request: StartupRequest) -> Outcome {
    let writes = matches!(&request, StartupRequest::Apply { .. });
    let method = ControlMethod::StartupSettings { request };
    let response = if writes {
        native.change(method, "airk service settings --setup")?
    } else {
        native.ask(method)?
    };
    match response {
        ControlResponse::StartupSettings { settings } => Answer::new(value(&settings)?, ""),
        ControlResponse::LoginStartupRefused { code, message } => {
            Err(refused(&code, &crate::contract::literal::visible(&message)))
        }
        response => Err(startup_failure(&response)),
    }
}

fn startup_failure(response: &ControlResponse) -> CliFailure {
    let mut error = refusal(response);
    if let ControlResponse::Failure { code } = response
        && let Some(message) = airk_core::startup_settings::startup_refusal_guidance(code)
    {
        error.error.message = message.into();
    }
    error
}

/// Removing the sign-in entry ends the instance that it started, so that
/// instance refuses. A restart from here puts an instance in its place that
/// can remove the entry, and the person needs one command. `restart` stops
/// only the instance that refused and names the one that the retry asks.
fn after_restart_if_in_use<N>(
    login: Option<bool>,
    running: &N,
    change: impl Fn(&N) -> Outcome,
    restart: impl FnOnce(&N) -> Result<N, CliFailure>,
) -> Outcome {
    match change(running) {
        Err(refused) if login == Some(false) && refused.error.code == "login_startup_in_use" => {
            let retried = restart(running).and_then(|started| change(&started));
            match retried {
                Ok(mut answer) => {
                    answer.text = format!(
                        "AIRK restarted once because it was started at sign-in.\n{}",
                        answer.text
                    );
                    Ok(answer)
                }
                Err(mut failure) => {
                    if failure.error.code == "service_instance_changed" {
                        failure.error.message =
                            "AIRK restarted while you were changing this setting. Run the command again."
                                .into();
                    }
                    Err(failure)
                }
            }
        }
        outcome => outcome,
    }
}

fn settings(native: &dyn Native, login: Option<bool>, keep: Option<bool>) -> Outcome {
    const COMMAND: &str = "airk service settings";
    let action = match login {
        None => LoginStartupAction::Status,
        Some(true) => LoginStartupAction::Install,
        Some(false) => LoginStartupAction::Uninstall,
    };
    let response = native.change(ControlMethod::LoginStartup { action }, COMMAND)?;
    let response = match response {
        ControlResponse::LoginStartupRefused { code, message } => {
            return Err(refused(&code, &crate::contract::literal::visible(&message)));
        }
        ControlResponse::Failure { ref code }
            if login.is_some() && code == "login_startup_unsupported" =>
        {
            native.ask(ControlMethod::LoginStartup {
                action: LoginStartupAction::Status,
            })?
        }
        ControlResponse::Failure { .. } => return Err(startup_failure(&response)),
        response => response,
    };
    let ControlResponse::LoginStartup { login: status } = &response else {
        return Err(refusal(&response));
    };
    if login.is_some_and(|wanted| status.registered != wanted || !status.supported) {
        let mut failure = if status.supported {
            refused("login_startup_unchanged", &login_text(status))
        } else {
            refused(
                "login_startup_unsupported",
                "AIRK cannot change here whether it starts when you sign in, and changed nothing. On Linux, only a new installation sets it, with --login-startup. A portable AIRK never starts by itself.",
            )
        };
        failure.data = Answer::new(json!({"login": value(status)?}), "")?
            .data
            .into();
        return Err(failure);
    }
    let mut running = native.ask(ControlMethod::KeepRunning { change: None })?;
    if let (Some(to), ControlResponse::KeepRunning { keep_running, .. }) = (keep, &running)
        && *keep_running != to
    {
        let change = Some(KeepRunningChange {
            from: *keep_running,
            to,
        });
        running = native.change(ControlMethod::KeepRunning { change }, COMMAND)?;
    }
    let ControlResponse::KeepRunning {
        keep_running,
        needed_by,
    } = &running
    else {
        return Err(refusal(&running));
    };
    Answer::new(
        json!({
            "login": value(status)?,
            "keep_running": keep_running,
            "needed_by": value(needed_by)?,
        }),
        format!(
            "{}\n{}",
            login_text(status),
            keep_running_text(*keep_running, needed_by)
        ),
    )
}

/// The choice and, because a watched folder makes `off` do nothing, what keeps
/// the service running now.
fn keep_running_text(keep: bool, needed_by: &[ServiceNeed]) -> String {
    if keep {
        return "Keep running while nothing uses AIRK: on".into();
    }
    let mut text = "Keep running while nothing uses AIRK: off".to_owned();
    if needed_by.is_empty() {
        text.push_str("\nNothing uses AIRK now. It ends after 3 minutes without use.");
        return text;
    }
    text.push_str("\nAIRK keeps running now because:");
    for need in needed_by {
        text.push_str(match need {
            ServiceNeed::WatchedFolders => {
                "\n  it watches at least one folder. To change that, use airk folder edit <folder> --watch off."
            }
            ServiceNeed::Work => "\n  a read, a job, a change or an update runs or waits.",
            ServiceNeed::Connection => "\n  an agent or a browser is connected.",
            ServiceNeed::BrowserSession => "\n  you are signed in to AIRK in a browser.",
        });
    }
    text
}

fn login_text(status: &LoginStartupStatus) -> String {
    if !status.supported {
        return status
            .detail
            .clone()
            .unwrap_or_else(|| "AIRK does not manage sign-in startup here.".into());
    }
    format!(
        "Start when you sign in: {}",
        if status.registered { "on" } else { "off" }
    )
}

/// Check the installed program files or, with `installer`, repair them. An
/// explicit control directory names a service and no installation, so the
/// installed AIRK of this account is then neither read nor repaired.
fn repair(
    selection: &Selection,
    installer: Option<&Path>,
    sha256: Option<&str>,
    yes: bool,
) -> Outcome {
    if selection.control.is_some() {
        return Err(refused(
            "repair_not_started",
            "Only an installed AIRK can be repaired. Run the command without an explicit service directory.",
        ));
    }
    let review = crate::repair::review()?;
    let Some(installer) = installer else {
        return repair_review(&review);
    };
    let answer = crate::repair::start(&review, installer, sha256, yes)?;
    repair_started(&review, answer)
}

fn repair_review(review: &Review) -> Outcome {
    let mut text = format!("AIRK {} in {}\n", review.version, review.program);
    if review.damage.is_empty() {
        text.push_str("Every program file is as installed.\n");
    } else {
        text.push_str("Program files that need repair:\n");
        for line in &review.damage {
            text.push_str(&format!("  {line}\n"));
        }
        text.push_str(&format!(
            "Download {} from {}, then run:\n  airk service repair --installer <file>{}\n",
            review.installer,
            crate::repair::release_page(&review.version),
            if cfg!(any(windows, target_os = "macos")) {
                ""
            } else {
                " --sha256 <digest>"
            },
        ));
    }
    Answer::new(json!(review), text)
}

/// On Windows the installer replaces this very program and runs on without it.
fn repair_started(review: &Review, answer: Value) -> Outcome {
    let text = if answer["finished"] == true {
        format!("AIRK {} is repaired.", review.version)
    } else {
        format!(
            "The installer is running. It stops AIRK while it repairs it.\nIts result will be in {}.\nCheck it with: airk service status",
            answer["result"].as_str().unwrap_or_default()
        )
    };
    Answer::new(answer, text)
}

/// A copy that was only extracted has no installation to repair.
pub(in crate::cli) fn portable_repair() -> Outcome {
    Err(refused(
        "repair_not_started",
        "A portable copy has no repair. Extract its ZIP again.",
    ))
}

/// Every place a command needs the installed service without starting it.
pub(in crate::cli) fn installed_control(selection: &Selection) -> Result<PathBuf, CliFailure> {
    match Located::installed(selection)? {
        Located::Explicit(control) => Ok(control),
        Located::Managed { .. } => Ok(PathBuf::from(&installed_exact()?.record.locations.state)),
    }
}

#[cfg(test)]
mod tests;

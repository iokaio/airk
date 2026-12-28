// SPDX-License-Identifier: Apache-2.0
//! Private service commands for setup, uninstall, recovery, containers and
//! qualification. They stay out of Help and completion, and keep their own
//! contract: `--output json`, bare documents on stdout and one
//! `airkctl_error:1` line on stderr.
//!
//! The raw service commands (`health`, `shutdown`, `register`, `prepare-*`,
//! `requests` and `rpc`) always name their control directory.
use super::{Context, Selection, VERSION, fail, installed_exact, json_line, print_compact, usage};
use crate::contract::{ErrorLine, ExitClass};
use airk_core::service::{ControlMethod, ControlResponse, ProjectBinding};
use clap::Subcommand;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The control directory of a command that setup or recovery runs.
#[derive(Clone, Debug, Default, clap::Args)]
pub(super) struct ControlDirectory {
    /// The service's control directory.
    #[arg(long)]
    runtime_dir: Option<PathBuf>,
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(super) enum ServiceCommand {
    /// Validate the native setup receipt for the current verified installation, without starting it.
    #[command(hide = true)]
    SetupReceipt,
    /// Remove this installation through its signed setup step.
    #[command(hide = true)]
    Uninstall {
        /// Confirm the uninstall without an interactive prompt.
        #[arg(long)]
        yes: bool,
        /// Confirm deletion of owned index data, service state, cache and logs.
        #[arg(long)]
        purge_indexes: bool,
    },
    /// Record a bounded client error (JSON on stdin) without needing the service to run.
    #[command(hide = true)]
    RecordError {
        #[command(flatten)]
        control: ControlDirectory,
        #[arg(long)]
        operation: String,
    },
    /// Mark a stuck stop or restart record abandoned (U80); a finished record is printed unchanged.
    #[command(hide = true)]
    AbandonLifecycle {
        #[command(flatten)]
        control: ControlDirectory,
        #[arg(long)]
        request_id: airk_core::identity::Sha256Digest,
    },
    /// Check that the service is running and healthy.
    #[command(hide = true)]
    Health {
        #[command(flatten)]
        control: ControlDirectory,
    },
    /// Ask the service to drain its workers and exit.
    #[command(hide = true)]
    Shutdown {
        #[command(flatten)]
        control: ControlDirectory,
    },
    /// Register --root/--data-dir/--collection. The data directory must exist.
    #[command(hide = true)]
    Register {
        #[command(flatten)]
        control: ControlDirectory,
    },
    /// Print the canonical registration for --root/--data-dir/--collection. Read-only.
    #[command(hide = true)]
    PrepareRegistration {
        #[command(flatten)]
        control: ControlDirectory,
    },
    /// Prepare a guarded configuration request for --service-project from stdin.
    #[command(hide = true)]
    PrepareConfiguration {
        #[command(flatten)]
        control: ControlDirectory,
    },
    /// Create reserved index storage for --service-project (owner-only on Unix).
    #[command(hide = true)]
    PrepareStorage {
        #[command(flatten)]
        control: ControlDirectory,
    },
    /// Saved client requests: list, prepare, retry or forget by nonce.
    #[command(hide = true)]
    Requests {
        #[command(flatten)]
        control: ControlDirectory,
        #[command(subcommand)]
        action: RequestsCommand,
    },
    /// Send one raw management request (ControlMethod JSON) and print the service's answer.
    #[command(hide = true)]
    Rpc {
        #[command(flatten)]
        control: ControlDirectory,
        #[arg(long, required_unless_present = "stdin", conflicts_with = "stdin")]
        request_file: Option<PathBuf>,
        /// Read bounded management JSON from stdin instead of a request file.
        #[arg(long)]
        stdin: bool,
    },
}

impl ServiceCommand {
    /// Whether a session refuses the command. The editor starts `setup-receipt`
    /// as its own process and calls none of the others, so every one is refused.
    /// A new command needs a decision here.
    pub(super) fn needs_owner(&self) -> bool {
        match self {
            // They stop the service, settle its lifecycle record or remove it.
            Self::Uninstall { .. } | Self::Shutdown { .. } | Self::AbandonLifecycle { .. } => true,
            // Setup, recovery, containers, upgrade and qualification.
            Self::SetupReceipt
            | Self::RecordError { .. }
            | Self::Health { .. }
            | Self::Register { .. }
            | Self::PrepareRegistration { .. }
            | Self::PrepareConfiguration { .. }
            | Self::PrepareStorage { .. }
            | Self::Requests { .. }
            | Self::Rpc { .. } => true,
        }
    }
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(super) enum RequestsCommand {
    /// Save a configuration request for --service-project from a draft --file, without submitting it.
    PrepareConfiguration {
        #[arg(long)]
        file: PathBuf,
    },
    /// Save a job request for --service-project (--kind index, inspect, reconcile, verify, recover or maintain).
    Prepare {
        #[arg(long, default_value = "index", value_parser = ["index", "inspect", "reconcile", "verify", "recover", "maintain"])]
        kind: String,
    },
    /// List saved client requests and their outcomes.
    List {
        /// Return the complete native journal observation, including capacity.
        #[arg(long)]
        full: bool,
    },
    /// Submit, or resubmit after an unknown outcome, a saved request by its nonce.
    Retry {
        nonce: airk_core::identity::Incarnation,
    },
    /// Discard a saved request record by its nonce.
    Forget {
        nonce: airk_core::identity::Incarnation,
    },
}

/// The control directory a raw service command must name.
fn explicit(
    cx: &mut Context,
    selection: &Selection,
    control: ControlDirectory,
) -> Result<PathBuf, u8> {
    control
        .runtime_dir
        .or_else(|| selection.control.clone())
        .ok_or_else(|| {
            usage(
                cx,
                "This service command needs an explicit --runtime-dir <control directory>.",
            )
        })
}

/// The named control directory, else the installation's after the full check.
fn installed_or(
    cx: &mut Context,
    selection: &Selection,
    control: ControlDirectory,
) -> Result<PathBuf, u8> {
    match control.runtime_dir.or_else(|| selection.control.clone()) {
        Some(control) => Ok(control),
        None => installed_exact()
            .map(|verified| PathBuf::from(&verified.record.locations.state))
            .map_err(|line| fail(cx, &line)),
    }
}

pub(super) fn service(cx: &mut Context, selection: Selection, command: ServiceCommand) -> u8 {
    run(cx, &selection, command).unwrap_or_else(|code| code)
}

fn run(cx: &mut Context, selection: &Selection, command: ServiceCommand) -> Result<u8, u8> {
    Ok(match command {
        ServiceCommand::SetupReceipt => {
            let installation = installed_exact().map_err(|line| fail(cx, &line))?;
            match crate::setup_receipt::observe(&installation) {
                Ok(observation) => json_line(cx, &observation),
                Err(error) => fail(cx, &error),
            }
        }
        ServiceCommand::Uninstall { yes, purge_indexes } => uninstall(cx, yes, purge_indexes)?,
        ServiceCommand::RecordError { control, operation } => {
            record_error(cx, selection, control, &operation)?
        }
        ServiceCommand::AbandonLifecycle {
            control,
            request_id,
        } => {
            let control = installed_or(cx, selection, control)?;
            match crate::service::request(
                &control,
                ControlMethod::AbandonLifecycle { id: request_id },
                VERSION,
            ) {
                // `airk runtime abandon-lifecycle` printed this shape.
                Ok(ControlResponse::LifecycleAbandoned { record }) => json_line(
                    cx,
                    &serde_json::json!({"status": "lifecycle", "record": record}),
                ),
                Ok(other) => fail(cx, &crate::service::refusal(&other)),
                Err(line) => fail(cx, &line),
            }
        }
        ServiceCommand::Health { control } => {
            let control = explicit(cx, selection, control)?;
            let health = health(cx, &control)?;
            print_compact(cx, &health)
        }
        ServiceCommand::Shutdown { control } => {
            let control = explicit(cx, selection, control)?;
            let ControlResponse::Health { observation } = health(cx, &control)? else {
                return Err(ExitClass::Internal.code());
            };
            control_reply(
                cx,
                crate::service::request_fenced(
                    &control,
                    ControlMethod::Shutdown,
                    VERSION,
                    Some(observation.instance),
                ),
                LIFECYCLE_CHECK,
            )
        }
        ServiceCommand::Register { control } => {
            let control = explicit(cx, selection, control)?;
            let project = planned(
                cx,
                selection,
                &control,
                airk_core::service::RegistrationStorage::Existing,
            )?;
            let check = format!(
                "Run airk service rpc --runtime-dir <control> with the same control directory and look for project {}.",
                project.binding
            );
            control_reply(
                cx,
                crate::service::request(&control, ControlMethod::Register { project }, VERSION),
                &check,
            )
        }
        ServiceCommand::PrepareRegistration { control } => {
            let control = explicit(cx, selection, control)?;
            let registration = planned(
                cx,
                selection,
                &control,
                airk_core::service::RegistrationStorage::Planned,
            )?;
            json_line(cx, &registration)
        }
        ServiceCommand::PrepareConfiguration { control } => {
            let control = explicit(cx, selection, control)?;
            let project = required_project(cx, selection)?;
            let draft = read_draft(cx, None).map_err(|line| fail(cx, &line))?;
            match crate::journal::configuration(&control, VERSION, project, draft) {
                Ok(request) => json_line(cx, &request),
                Err(line) => fail(cx, &line),
            }
        }
        ServiceCommand::PrepareStorage { control } => {
            let control = explicit(cx, selection, control)?;
            let project = required_project(cx, selection)?;
            match crate::registration::prepare_storage(&control, VERSION, project) {
                Ok(registration) => json_line(cx, &registration),
                Err(line) => fail(cx, &line),
            }
        }
        ServiceCommand::Requests { control, action } => {
            let control = explicit(cx, selection, control)?;
            requests(cx, selection, &control, action)?
        }
        ServiceCommand::Rpc {
            control,
            request_file,
            stdin,
        } => {
            let control = explicit(cx, selection, control)?;
            rpc(cx, &control, request_file.filter(|_| !stdin).as_deref())
        }
    })
}

fn health(cx: &mut Context, control: &Path) -> Result<ControlResponse, u8> {
    match crate::service::request(control, ControlMethod::Health, VERSION) {
        Ok(response @ ControlResponse::Health { .. }) => Ok(response),
        Ok(other) => Err(fail(cx, &crate::service::refusal(&other))),
        Err(line) => Err(fail(cx, &line)),
    }
}

fn planned(
    cx: &mut Context,
    selection: &Selection,
    control: &Path,
    storage: airk_core::service::RegistrationStorage,
) -> Result<airk_core::service::ProjectRegistration, u8> {
    let Some(data) = selection.data_dir.as_deref() else {
        return Err(fail(
            cx,
            &crate::registration::failed("service registration requires explicit --data-dir"),
        ));
    };
    crate::registration::plan(
        control,
        VERSION,
        &selection.root,
        data,
        &selection.collection,
        storage,
    )
    .map_err(|line| fail(cx, &line))
}

fn required_project(cx: &mut Context, selection: &Selection) -> Result<ProjectBinding, u8> {
    selection
        .project
        .ok_or_else(|| usage(cx, "This service command requires --service-project."))
}

fn uninstall(cx: &mut Context, yes: bool, purge_indexes: bool) -> Result<u8, u8> {
    use airk_core::install_record::{IndexDeletion, Installer};
    if !yes {
        return Err(usage(
            cx,
            "service uninstall requires --yes to confirm removal",
        ));
    }
    if let Some(value) =
        crate::uninstall::resume_started(purge_indexes).map_err(|line| fail(cx, &line))?
    {
        return Ok(report_uninstall(cx, &value));
    }
    if let Ok(pointer) = crate::install::pointer_path()
        && let Ok(Some(image)) = airk_ipc::install_reader::read_metadata(&pointer)
        && let Some(message) =
            airk_ipc::install_reader::retired_portable_refusal(&pointer, None, Some(&image.record))
    {
        return Err(fail(
            cx,
            &ErrorLine::new(
                ExitClass::InstallationUnverified,
                "portable_registration_retired",
                false,
                &message,
            ),
        ));
    }
    let verified = installed_exact()
        .map_err(crate::uninstall::explain_unverified)
        .map_err(|line| fail(cx, &line))?;
    let deletion = if purge_indexes {
        IndexDeletion::Purge
    } else if verified.record.installed_by.installer == Installer::Portable
        || cfg!(windows) && verified.record.installed_by.installer == Installer::Inno
    {
        IndexDeletion::Keep
    } else {
        return Err(usage(
            cx,
            "installer-managed removal requires --yes --purge-indexes",
        ));
    };
    match crate::uninstall::launch(&verified, deletion) {
        Ok(value) => Ok(report_uninstall(cx, &value)),
        Err(line) => Err(fail(cx, &line)),
    }
}

pub(super) fn report_uninstall(
    cx: &mut Context<'_, '_>,
    result: &crate::uninstall::UninstallResult,
) -> u8 {
    let value = &result.value;
    let receipt = value["receipt"]
        .as_str()
        .expect("uninstall result has receipt path");
    if cfg!(windows) {
        let _ = writeln!(
            cx.io.stderr,
            "AIRK removal continues in the background. Check the result in {receipt}. If the receipt does not appear after removal stops, run the AIRK uninstaller again."
        );
    } else if value["delete_indexes"] == "purge" {
        let _ = writeln!(
            cx.io.stderr,
            "AIRK removal finished. Setup will report any files it kept."
        );
    } else {
        let _ = writeln!(
            cx.io.stderr,
            "AIRK removal finished. See {receipt} for the result and any files kept."
        );
    }
    // json_line flushes the result. Preserve it and the recovery evidence
    // if the pipe closed before the caller could receive it.
    let code = json_line(cx, value);
    #[cfg(unix)]
    if code == 0 {
        result.retire(cx.io.stderr);
    }
    code
}

/// `service record-error` (M14; U75), printing `{"recorded":true}`.
fn record_error(
    cx: &mut Context,
    selection: &Selection,
    control: ControlDirectory,
    operation: &str,
) -> Result<u8, u8> {
    let input = crate::record::bounded(&mut cx.io.stdin).map_err(|line| fail(cx, &line))?;
    let control = installed_or(cx, selection, control)?;
    match crate::record::by_service(&control, operation, &input, VERSION) {
        Ok(crate::record::Recorded::ByService) => {}
        Ok(crate::record::Recorded::ServiceDown) => {
            installed_exact()
                .and_then(|verified| {
                    crate::record::by_role(&verified.airk, &control, operation, &input)
                })
                .map_err(|line| fail(cx, &line))?;
        }
        Err(line) => return Err(fail(cx, &line)),
    }
    Ok(json_line(cx, &serde_json::json!({"recorded": true})))
}

/// At most `limit` bytes of `input`, as `airk`'s `bounded` read them.
fn bounded(input: &mut dyn std::io::Read, limit: u64) -> Result<Vec<u8>, ErrorLine> {
    use std::io::Read;
    let mut bytes = Vec::new();
    Read::take(input, limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| crate::registration::failed(&error.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(crate::registration::failed(
            "native input exceeds byte budget",
        ));
    }
    Ok(bytes)
}

/// A configuration draft from a file or standard input (16 KiB), parsed as
/// `airk` parsed it.
fn read_draft(
    cx: &mut Context,
    file: Option<&Path>,
) -> Result<airk_core::service_configuration::ConfigurationDraft, ErrorLine> {
    let limit = airk_core::service_configuration::MAX_CONFIGURATION_BYTES as u64;
    let bytes = match file {
        Some(file) => {
            let mut file = std::fs::File::open(file)
                .map_err(|error| crate::registration::failed(&error.to_string()))?;
            bounded(&mut file, limit)?
        }
        None => bounded(cx.io.stdin, limit)?,
    };
    serde_json::from_slice(&bytes).map_err(|error| crate::registration::failed(&error.to_string()))
}

/// `service requests …`: every step goes to the named control directory.
fn requests(
    cx: &mut Context,
    selection: &Selection,
    control: &Path,
    action: RequestsCommand,
) -> Result<u8, u8> {
    let prepared = |nonce: airk_core::identity::Incarnation| serde_json::json!({"prepared": nonce, "submitted": false});
    let line = |cx: &mut Context, result: Result<Value, ErrorLine>| match result {
        Ok(value) => json_line(cx, &value),
        Err(error) => fail(cx, &error),
    };
    Ok(match action {
        RequestsCommand::PrepareConfiguration { file } => {
            let project = required_project(cx, selection)?;
            let nonce = read_draft(cx, Some(&file)).and_then(|draft| {
                crate::journal::prepare_configuration(control, VERSION, project, draft)
            });
            line(cx, nonce.map(prepared))
        }
        RequestsCommand::Prepare { kind } => {
            let project = required_project(cx, selection)?;
            let Ok(kind) = serde_json::from_value(serde_json::json!(kind)) else {
                return Err(usage(cx, "unknown job kind"));
            };
            let nonce = crate::journal::prepare(control, VERSION, project, kind);
            line(cx, nonce.map(prepared))
        }
        RequestsCommand::List { full: true } => {
            match crate::journal::list_with_capacity(control, VERSION) {
                Ok((pending, capacity)) => {
                    print_compact(cx, &ControlResponse::ClientRequests { pending, capacity })
                }
                Err(error) => fail(cx, &error),
            }
        }
        // The default array keeps the journal's entry and field order.
        RequestsCommand::List { full: false } => match crate::journal::list(control, VERSION) {
            Ok(pending) => json_line(cx, &pending),
            Err(error) => fail(cx, &error),
        },
        RequestsCommand::Retry { nonce } => match crate::journal::submit(control, VERSION, nonce) {
            Ok(response) => {
                let printed = print_compact(cx, &response);
                match crate::journal::forget(control, VERSION, nonce) {
                    Ok(_) => printed,
                    Err(error) => fail(cx, &error),
                }
            }
            Err(error) => fail(cx, &error),
        },
        RequestsCommand::Forget { nonce } => {
            let forgotten = crate::journal::forget(control, VERSION, nonce);
            line(
                cx,
                forgotten.map(
                    |_| serde_json::json!({"forgotten": nonce, "native_work_canceled": false}),
                ),
            )
        }
    })
}

/// `service rpc` (P0 decision, U6): one raw `ControlMethod` through the
/// metadata relay filter, then the service's `Health` and the request fenced
/// to that instance. A `Connection` is never printed.
fn rpc(cx: &mut Context, control: &Path, request_file: Option<&Path>) -> u8 {
    let limit = airk_core::service::MAX_FRAME_BYTES as u64;
    let bytes = match request_file.map(std::fs::File::open) {
        None => bounded(cx.io.stdin, limit),
        Some(Ok(mut file)) => bounded(&mut file, limit),
        Some(Err(error)) => Err(crate::registration::failed(&error.to_string())),
    };
    let method: ControlMethod = match bytes.and_then(|bytes| {
        serde_json::from_slice(&bytes)
            .map_err(|error| crate::registration::failed(&error.to_string()))
    }) {
        Ok(method) => method,
        Err(line) => return fail(cx, &line),
    };
    if matches!(method, ControlMethod::Connect { .. }) {
        return fail(
            cx,
            &crate::registration::failed(
                "metadata RPC cannot expose evidence credentials; use the read commands",
            ),
        );
    }
    let failure = |code: &str| ControlResponse::Failure { code: code.into() };
    if let Some(code) = method.metadata_relay_refusal() {
        return print_compact(cx, &failure(code));
    }
    let health = match crate::service::request(control, ControlMethod::Health, VERSION) {
        Ok(ControlResponse::Health { observation }) => observation,
        Ok(ControlResponse::Incompatible { .. }) => {
            return print_compact(cx, &failure("service_protocol_incompatible"));
        }
        Ok(_) | Err(_) => return print_compact(cx, &failure("service_unavailable")),
    };
    if matches!(method, ControlMethod::Health) {
        return print_compact(
            cx,
            &ControlResponse::Health {
                observation: health,
            },
        );
    }
    let response = crate::service::request_fenced(control, method, VERSION, Some(health.instance))
        .unwrap_or_else(|_| failure("service_request_outcome_unknown"));
    let response = match response {
        ControlResponse::Connection { .. } => failure("console_brokerage_forbidden"),
        response => response,
    };
    print_compact(cx, &response)
}

fn control_reply(cx: &mut Context, reply: Result<ControlResponse, ErrorLine>, check: &str) -> u8 {
    match reply {
        Ok(response) => print_control_with_check(cx, &response, check),
        Err(mut line) => {
            if line.class == ExitClass::Internal {
                line.class = ExitClass::OutcomeUnknown;
                line.code = "service_request_outcome_unknown".into();
            }
            fail_with_outcome_check(cx, line, check)
        }
    }
}

fn print_control_with_check(cx: &mut Context, response: &ControlResponse, check: &str) -> u8 {
    let printed = print_compact(cx, response);
    if matches!(response, ControlResponse::Failure { code }
            if code == crate::service::REGISTRY_OUTCOME_UNKNOWN)
    {
        return fail_with_outcome_check(cx, crate::service::refusal(response), check);
    }
    report_control_error(cx, response).unwrap_or(printed)
}

fn fail_with_outcome_check(cx: &mut Context, mut line: ErrorLine, check: &str) -> u8 {
    if line.class == ExitClass::OutcomeUnknown {
        let remaining =
            crate::contract::MAX_ERROR_MESSAGE_CHARS.saturating_sub(check.chars().count() + 1);
        if let Some((end, _)) = line.message.char_indices().nth(remaining) {
            line.message.truncate(end);
        }
        line.message.push(' ');
        line.message.push_str(check);
    }
    fail(cx, &line)
}

const LIFECYCLE_CHECK: &str = "Run airk service status --service-runtime-dir <control> with the same control directory to check the running instance and pending lifecycle.";

fn report_control_error(cx: &mut Context, response: &ControlResponse) -> Option<u8> {
    let code = match response {
        ControlResponse::Failure { code } => {
            let mut line = crate::service::refusal(response);
            if code != crate::service::REGISTRY_OUTCOME_UNKNOWN {
                line.message = match crate::journal::refusal_guidance(code) {
                    Some(guidance) => format!("native request refused: {code}; {guidance}"),
                    None => format!("native request refused: {code}"),
                };
            }
            fail(cx, &line)
        }
        ControlResponse::CatalogIndexNameConflict { .. } => {
            fail(cx, &crate::service::refusal(response))
        }
        ControlResponse::CatalogOutcomeUnknown { code, .. } => {
            let mut line = ErrorLine::new(
                ExitClass::OutcomeUnknown,
                code,
                false,
                &format!("native request refused: {code}"),
            );
            line.native = serde_json::to_value(response).ok();
            fail(cx, &line)
        }
        ControlResponse::SourceChangeBusy { code, busy } => {
            let mut line = ErrorLine::new(
                ExitClass::Refused,
                code,
                true,
                &format!(
                    "native request refused: {code}; {} {}",
                    busy.summary(),
                    busy.action_guidance()
                ),
            );
            line.native = serde_json::to_value(response).ok();
            fail(cx, &line)
        }
        ControlResponse::Incompatible { .. } => {
            let mut line = crate::service::refusal(response);
            line.message = "native request protocol is incompatible".into();
            fail(cx, &line)
        }
        _ => return None,
    };
    Some(code)
}

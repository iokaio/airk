// SPDX-License-Identifier: Apache-2.0
//! `airk doctor`: read-only checks of the installation, the service, storage
//! and, when asked, of folders or one reviewed change. It never starts the
//! service.
use super::{
    super::{Context, Selection, VERSION, installation_of, reads, service_state_for},
    Answer, Catalog, InScope, JsonOutput, Native, Outcome, finish,
    index::{self, STATUS_TOOL},
    refusal,
    review::{self, RequestId, State},
    service::status_text,
    shown_path, value,
};
use crate::{
    contract::{
        ExitClass, Installation, InstallationState, PairState, STATUS_SCHEMA, ServiceState,
        ServiceStatus,
        reads::ReadBase,
        reply::{CliError, CliFailure, NativeData},
    },
    install::{Discovery, Verified},
    service::ServiceControl,
};
use airk_core::service::{ControlMethod, ControlResponse};
use airk_ipc::{install_shortcut, portable::Package};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub(in crate::cli) struct DoctorCommand {
    /// Also check the indexes of this folder or group: NAME, folder:NAME, group:NAME or a stable ID.
    #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
    base: Option<String>,
    /// Also show whether the reviewed change with this request ID was applied.
    #[arg(long, value_name = "REQUEST-ID")]
    request: Option<String>,
    #[command(flatten)]
    pub output: JsonOutput,
}

/// What the checks look at.
struct Subject {
    installation: Installation,
    control: Option<PathBuf>,
    shortcut: Value,
    location: Value,
    /// Text about the package or the shortcut.
    text: String,
}

pub(in crate::cli) fn run(
    cx: &mut Context,
    selection: &Selection,
    command: DoctorCommand,
    portable: Option<&Package>,
) -> u8 {
    let output = command.output;
    let outcome = checked(command).and_then(|(base, request)| {
        let attempt = reads::attempt(cx, STATUS_TOOL)?;
        let subject = match portable {
            Some(package) => portable_subject(package)?,
            None => subject(selection),
        };
        let service = if portable.is_some() && subject.control.is_none() {
            ServiceState::NotRunning
        } else {
            service_state_for(
                subject.control.as_deref(),
                portable.map(Package::service_digest),
                None,
            )?
        };
        let native = bound(subject.control.as_deref(), &service);
        report(
            subject,
            service,
            native.as_ref().map(|native| native as &dyn Native),
            base.as_ref(),
            request.as_ref(),
            &attempt,
        )
    });
    finish(cx, "doctor", output, outcome)
}

/// Refuse malformed options before any check runs.
fn checked(command: DoctorCommand) -> Result<(Option<ReadBase>, Option<RequestId>), CliFailure> {
    Ok((
        command
            .base
            .map(|base| InScope { base }.parse())
            .transpose()?,
        command.request.map(|id| id.parse()).transpose()?,
    ))
}

fn subject(selection: &Selection) -> Subject {
    let place = |control: Option<&Path>, installed: Option<&Verified>| {
        let locations = installed.map(|installed| &installed.record.locations);
        json!({
            "program": locations.map(|at| &at.program),
            "data": locations.map(|at| &at.data),
            "state": control.map(|control| control.display().to_string()),
            "cache": locations.map(|at| &at.cache),
            "logs": locations.map(|at| &at.logs),
        })
    };
    if let Some(control) = &selection.control {
        return Subject {
            installation: Installation {
                state: InstallationState::Unverified,
                airk_version: None,
                pair: None,
                install_id: None,
            },
            shortcut: Value::Null,
            location: place(Some(control), None),
            control: Some(control.clone()),
            text: String::new(),
        };
    }
    let discovery = crate::install::discover();
    let (installation, _) = installation_of(&discovery);
    let Discovery::Verified(verified) = discovery else {
        return Subject {
            installation,
            control: None,
            shortcut: Value::Null,
            location: place(None, None),
            text: String::new(),
        };
    };
    let control = PathBuf::from(&verified.record.locations.state);
    let (shortcut, text) = shortcut(install_shortcut::observe(&verified));
    Subject {
        installation,
        location: place(Some(&control), Some(&verified)),
        control: Some(control),
        shortcut,
        text,
    }
}

/// The selected launcher, as setup's receipts prove it.
fn shortcut(observed: anyhow::Result<install_shortcut::Observation>) -> (Value, String) {
    use install_shortcut::Observation;
    let row = |state: &str| json!({"state": state, "name": null, "path": null});
    match observed {
        Ok(Observation::Selected(selected)) => {
            let raw = selected.launcher_path.display().to_string();
            (
                json!({
                    "state": "selected",
                    "name": selected.alias,
                    "path": raw,
                }),
                format!(
                    "Shortcut: {} ({})\nUse the shortcut's full path or put its directory before conflicting commands on PATH.\n",
                    selected.alias,
                    shown_path(&raw)
                ),
            )
        }
        Ok(Observation::None) => (row("none"), "Shortcut: none\n".into()),
        Ok(Observation::NoReceipt) => (
            row("not_recorded"),
            "Shortcut: no recorded selection\n".into(),
        ),
        Err(error) => (
            row("unverified"),
            format!("Shortcut verification failed: {error:#}\n"),
        ),
    }
}

fn portable_subject(package: &Package) -> Result<Subject, CliFailure> {
    let program = package.program().display().to_string();
    let storage = package.control();
    let storage = storage.parent().unwrap_or(&storage).display().to_string();
    Ok(Subject {
        installation: Installation {
            state: InstallationState::NotFound,
            airk_version: Some(VERSION.into()),
            pair: Some(PairState::Exact),
            install_id: None,
        },
        control: crate::portable::existing_control(package)?,
        shortcut: Value::Null,
        text: format!(
            "Portable AIRK {VERSION}: {}\nPortable storage: {}\n",
            shown_path(&program),
            shown_path(&storage)
        ),
        location: json!({
            "program": program,
            "data": storage,
            "state": package.control().display().to_string(),
            "cache": null,
            "logs": null,
        }),
    })
}

/// The instance the status describes. Later checks ask only that one.
fn bound(control: Option<&Path>, service: &ServiceState) -> Option<ServiceControl> {
    let ServiceState::Running { health, .. } = service else {
        return None;
    };
    let instance = health["instance"].as_str()?.parse().ok()?;
    Some(ServiceControl::observed(control?.to_owned(), instance))
}

/// The complete document. A check that was asked for and failed fails the
/// command, which then still carries every other finding.
fn report(
    subject: Subject,
    service: ServiceState,
    native: Option<&dyn Native>,
    base: Option<&ReadBase>,
    request: Option<&RequestId>,
    attempt: &airk_core::read_attempt::ReadAttemptBudget,
) -> Outcome {
    let status = ServiceStatus {
        schema: STATUS_SCHEMA.into(),
        installation: subject.installation,
        service,
    };
    let client = std::env::current_exe()
        .ok()
        .map(|path| path.display().to_string());
    let mut text = format!(
        "AIRK {VERSION}: {}\n{}{}",
        client
            .as_deref()
            .map(shown_path)
            .as_deref()
            .unwrap_or("unknown location"),
        subject.text,
        status_text(&status)
    );
    if let Some(control) = &subject.control {
        text.push_str(&format!(
            "Service state: {}\n",
            shown_path(&control.display().to_string())
        ));
    }
    let mut document = value(&status)?;
    document["client"] = json!({
        "path": client, "version": VERSION, "sha256": crate::own_digest(),
    });
    document["shortcut"] = subject.shortcut;
    document["location"] = subject.location;
    document["storage"] = storage(native)?;
    let mut failed = None;
    if let Some(base) = base {
        let folders = running(native).and_then(|native| {
            let folders = Catalog::read(native)?.whole_folders(native, base)?;
            index::status(native, &folders, attempt)
        });
        match folders {
            Ok(answer) => {
                document["folders"] = json!(answer.data.get("folders"));
                text.push_str(&answer.text);
            }
            Err(failure) => {
                if let Some(data) = &failure.data {
                    document["folders"] = json!(data.get("folders"));
                }
                failed = Some(failure);
            }
        }
    }
    if let Some(id) = request {
        match running(native).and_then(|native| review::receipt(native, id)) {
            Ok(saved) => {
                text.push_str(match saved.state() {
                    State::Applied => "Request: applied\n",
                    State::Running => "Request: accepted, not finished. To finish it, run the same command with --apply and this request ID.\n",
                    State::NotApplied => "Request: not applied\n",
                });
                document["request"] = saved.document;
            }
            Err(failure) => failed = failed.or(Some(failure)),
        }
    }
    match failed {
        Some(failure) => Err(failure.with_data(NativeData::document(document)?)),
        None => Answer::new(document, text),
    }
}

fn running(native: Option<&dyn Native>) -> Result<&dyn Native, CliFailure> {
    native.ok_or_else(|| {
        CliFailure::new(
            ExitClass::ServiceMissing,
            CliError::new(
                "service_unavailable",
                false,
                "This check needs the running AIRK service.",
            ),
        )
        .with_hint("airk service start")
    })
}

/// Storage sizes, when the service runs. Its absence is a finding, not a
/// failure of the command.
fn storage(native: Option<&dyn Native>) -> Result<Value, CliFailure> {
    let unavailable = || json!({"state": "unavailable", "inventory": null});
    let Some(native) = native else {
        return Ok(unavailable());
    };
    match native.ask(ControlMethod::StorageInventory {}) {
        Ok(ControlResponse::StorageInventory { inventory }) => {
            Ok(json!({"state": "available", "inventory": value(&inventory)?}))
        }
        Ok(other) => {
            let mut row = unavailable();
            row["code"] = json!(refusal(&other).error.code);
            Ok(row)
        }
        Err(failure) => {
            let mut row = unavailable();
            row["code"] = json!(failure.error.code);
            Ok(row)
        }
    }
}

#[cfg(test)]
mod tests;

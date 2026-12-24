// SPDX-License-Identifier: Apache-2.0
//! `airk mcp test`: whether a client's connection works, stage by stage.
//! `airk_ipc::agent_clients::check` does the test as the client would. This
//! module says why AIRK does not run, and shows the report. It starts nothing.
use super::{
    super::{
        super::{Context, Selection, reads, service_state_for},
        Answer, Catalog, JsonOutput, Native, Outcome,
        index::{self, STATUS_TOOL},
        observe_until,
        service::installed_control,
        shown_path,
        skills::{client_name, write},
        value,
    },
    setup::{endpoint, failure, project},
};
use crate::contract::{
    ExitClass, ServiceState,
    literal::{quoted, visible},
    reply::{CliError, CliFailure, NativeData},
};
use airk_core::{
    agent_clients::{
        check::{ConnectionReport, Stage, StageReport, StageState},
        setup::{Client, LocationKind},
    },
    service_logs::{LogKind, LogRecord},
};
use airk_ipc::agent_clients::{
    check::{Ended, IndexCause, TIME, Test},
    setup::ClientSettings,
};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(clap::Args)]
pub(in crate::cli) struct TestCommand {
    #[arg(value_parser = client_name())]
    client: Client,
    /// Test this project's settings file instead of your user settings.
    #[arg(long, value_name = "PATH")]
    project_folder: Option<PathBuf>,
    #[command(flatten)]
    output: JsonOutput,
}

/// What this command knows of the service before it asks as the client does.
pub(super) struct Service {
    /// The service's own address for agents, or why there is none.
    pub address: Result<Option<String>, Ended>,
    pub native: Option<Box<dyn Native>>,
}

impl Service {
    fn down(ended: Ended) -> Self {
        Self {
            address: Err(ended),
            native: None,
        }
    }
}

pub(super) fn test(
    cx: &mut Context,
    settings: &ClientSettings,
    service: impl FnOnce(Instant) -> Result<Service, CliFailure>,
    command: TestCommand,
) -> u8 {
    const NAME: &str = "mcp test";
    let deadline = Instant::now() + TIME;
    let TestCommand {
        client,
        project_folder,
        output,
    } = command;
    let run = || -> Result<ConnectionReport, CliFailure> {
        let project = project(project_folder)?;
        let attempt = reads::attempt(cx, STATUS_TOOL)?;
        let Service { address, native } = service(deadline)?;
        // Only for a folder that the agent route named itself. `native` ends its
        // questions by the deadline, and then the report has no cause.
        let cause = |id| -> Option<IndexCause> {
            let native = native.as_deref()?;
            let library = Catalog::read(native).ok()?;
            let folder = library.entry(library.by_id(id)?);
            index::cause(native, &folder, &attempt)
        };
        settings
            .check(Test {
                client,
                project: project.as_deref(),
                service: address,
                cause: &cause,
                deadline,
            })
            .map_err(failure)
    };
    let report = match run() {
        Ok(report) => report,
        Err(failure) => return write(cx, NAME, output, Err(failure)),
    };
    let outcome = outcome(&report);
    // For a person the report is the answer, also when a stage did not pass.
    match (output.json, outcome) {
        (false, Err(failure)) if failure.data.is_some() => {
            let shown = Answer::new(serde_json::json!({}), text(&report));
            match write(cx, NAME, output, shown) {
                0 => failure.class.code(),
                code => code,
            }
        }
        (_, outcome) => write(cx, NAME, output, outcome),
    }
}

/// Success only when every stage passed. Otherwise the failure has the code of
/// the stage that ended the test, and the complete report.
fn outcome(report: &ConnectionReport) -> Outcome {
    let document = value(report)?;
    let Some(ended) = report.ended_at() else {
        return Answer::new(document, text(report));
    };
    let mut failure = CliFailure::new(
        class(ended),
        CliError::new(&ended.code, false, &ended.message),
    );
    if let Some(next) = &ended.next {
        failure = failure.with_hint(next);
    }
    Err(failure.with_data(NativeData::document(document)?))
}

fn class(ended: &StageReport) -> ExitClass {
    match (ended.stage, ended.code.as_str()) {
        (Stage::Service, INCOMPATIBLE) => ExitClass::IncompatiblePair,
        (Stage::Service, _) => ExitClass::ServiceMissing,
        _ => ExitClass::Refused,
    }
}

const INCOMPATIBLE: &str = "service_incompatible";

/// The installed service as it is now, asked until `until`.
pub(super) fn service(selection: &Selection, until: Instant) -> Result<Service, CliFailure> {
    let control = installed_control(selection)?;
    let state = service_state_for(Some(&control), None, Some(until));
    // An answer that the deadline cut says nothing about the service.
    if Instant::now() >= until && !matches!(state, Ok(ServiceState::Running { .. })) {
        return Ok(timed_out_service());
    }
    Ok(match state {
        Ok(ServiceState::Running { .. }) => {
            return running(until, || Ok(Box::new(observe_until(selection, until)?)));
        }
        Ok(ServiceState::Incompatible { code }) => Service::down(Ended::failed(
            INCOMPATIBLE,
            format!("The AIRK that runs has another version than this command ({code})."),
            "Finish the update of AIRK, or start it again with: airk service restart",
        )),
        Ok(ServiceState::NotRunning | ServiceState::Unknown) => {
            Service::down(Down::of(&control, until).ended())
        }
        Err(line) => Service::down(Ended::failed(
            "service_unanswered",
            format!(
                "AIRK runs, but it does not answer this command ({}).",
                line.code
            ),
            "Look at: airk service status",
        )),
    })
}

fn timed_out_service() -> Service {
    Service::down(Ended::failed(
        "service_unanswered",
        "AIRK did not answer in the time of this test.",
        "Look at: airk service status",
    ))
}

fn running(
    until: Instant,
    observe: impl FnOnce() -> Result<Box<dyn Native>, CliFailure>,
) -> Result<Service, CliFailure> {
    let native = match observe() {
        Err(_) if Instant::now() >= until => return Ok(timed_out_service()),
        observed => observed?,
    };
    let address = if Instant::now() < until {
        endpoint(native.as_ref()).ok()
    } else {
        None
    };
    Ok(Service {
        address: Ok(address),
        native: Some(native),
    })
}

/// What the files of a stopped service say, as far as the time allows.
#[derive(Default)]
struct Down {
    /// Why an unfinished setup refuses every start.
    unfinished: Option<String>,
    /// The user stopped it.
    stopped: bool,
    /// How the last run ended.
    last: Option<LogRecord>,
}

impl Down {
    fn of(control: &Path, until: Instant) -> Self {
        let late = || Instant::now() >= until;
        let verified = match crate::install::discover() {
            crate::install::Discovery::Verified(verified) => Some(verified),
            _ => None,
        };
        let pointer = crate::install::pointer_path().ok();
        let locations = verified.as_ref().map(|verified| &verified.record.locations);
        let records = (!late())
            .then(|| {
                let rings = crate::logs::locate(control, locations).ok()?;
                crate::logs::recent(control, &rings, 32).ok()
            })
            .flatten()
            .map(|page| page.records)
            .unwrap_or_default();
        Self {
            unfinished: pointer.and_then(|pointer| {
                airk_ipc::install_reader::start_refusal(&pointer, Some(control))
            }),
            stopped: verified.as_ref().is_some_and(|verified| {
                crate::saved_state::explicitly_stopped(&verified.airk, control, until) == Some(true)
            }),
            last: records.into_iter().rev().find(|record| {
                matches!(
                    record.kind,
                    LogKind::ServiceStarted | LogKind::ServiceStopped | LogKind::ServiceFailed
                )
            }),
        }
    }

    fn ended(self) -> Ended {
        const START: &str = "Start it with: airk service start";
        if let Some(refusal) = self.unfinished {
            return Ended::failed(
                "setup_unfinished",
                format!(
                    "AIRK does not run, and an unfinished setup refuses to start it. {refusal}"
                ),
                "Finish that setup, then test again.",
            );
        }
        if self.stopped {
            return Ended::failed(
                "service_stopped",
                "AIRK does not run, because it was stopped. It stays stopped until you start it.",
                START,
            );
        }
        match self.last {
            Some(record) if record.kind == LogKind::ServiceFailed => {
                let code = record.code.unwrap_or_else(|| "no code".into());
                Ended::failed(
                    "service_start_failed",
                    format!("AIRK does not run. It ended with an error the last time ({code})."),
                    "Read why with: airk service logs",
                )
            }
            _ => Ended::failed("service_not_running", "AIRK does not run.", START),
        }
    }
}

fn text(report: &ConnectionReport) -> String {
    let mut text = String::new();
    let mut row = |heading: &str, value: &str| {
        let _ = writeln!(text, "{heading:<15}{value}");
    };
    row("Client", report.client.label());
    row("Settings file", &shown_path(&report.file));
    if let Some(key) = &report.server_key {
        row("Entry", &quoted(key));
    }
    if let Some(url) = &report.url {
        row("Address", &visible(url));
    }
    if let Some(location) = &report.location {
        let kind = match location.kind {
            LocationKind::Folder => "folder",
            LocationKind::Group => "group",
        };
        row("Starts in", &format!("{kind} {}", quoted(&location.name)));
    }
    text.push('\n');
    for stage in &report.stages {
        let state = match stage.state {
            StageState::Passed => "passed",
            StageState::Failed => "failed",
            StageState::NotTestable => "not testable",
            StageState::Skipped => "skipped",
        };
        let _ = write!(text, "{:<10}{state}", stage.stage.label());
        if stage.state != StageState::Skipped {
            let _ = write!(text, "\n  {}", visible(&stage.message));
            if let Some(next) = &stage.next {
                let _ = write!(text, "\n  Next: {}", visible(next));
            }
        }
        text.push('\n');
    }
    if let Some(opened) = &report.citation {
        let lines = opened
            .lines
            .map(|lines| format!(":{}-{}", lines.start, lines.end))
            .unwrap_or_default();
        let _ = writeln!(text, "\nOpened {}{lines}", quoted(&opened.path));
    }
    let _ = writeln!(
        text,
        "\n{}{}",
        if report.verified {
            "The connection works. "
        } else {
            ""
        },
        report.note
    );
    text
}

#[cfg(test)]
mod tests;

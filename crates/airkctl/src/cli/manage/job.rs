// SPDX-License-Identifier: Apache-2.0
//! `airk job`: the indexing jobs of the library.
use super::{
    super::{Context, Selection},
    Answer, Catalog, JsonOutput, Native, Outcome, connect, finish, refusal, value,
};
use crate::contract::{
    ExitClass,
    reads::{parse_wait, read_base},
    reply::{CliError, CliFailure, NativeData},
};
use airk_core::{
    identity::Sha256Digest,
    index_freshness::FailureCode,
    service::{ControlMethod, ControlResponse, JobOutcome, JobRecord, JobState, ManagementRetry},
};
use clap::Subcommand;
use serde_json::json;
use std::time::{Duration, Instant};

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum JobCommand {
    /// List running and waiting jobs.
    List {
        /// Only the jobs of this folder or group: NAME, folder:NAME, group:NAME or a stable ID.
        #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
        base: Option<String>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Show one job.
    Show {
        /// The job ID.
        #[arg(value_parser = job_id)]
        id: Sha256Digest,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Wait until a job has finished. A failed or canceled job exits 1.
    Wait {
        /// The job ID.
        #[arg(value_parser = job_id)]
        id: Sha256Digest,
        /// Stop waiting after this time, such as 30s, 10m or 2h. The job goes on.
        #[arg(long, value_name = "DURATION")]
        timeout: Option<String>,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Cancel a waiting or running job.
    Cancel {
        /// The job ID.
        #[arg(value_parser = job_id)]
        id: Sha256Digest,
        #[command(flatten)]
        output: JsonOutput,
    },
}

fn job_id(value: &str) -> Result<Sha256Digest, String> {
    value
        .parse()
        .map_err(|_| "a job ID is 64 lowercase hexadecimal characters".into())
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: JobCommand) -> u8 {
    match command {
        JobCommand::List { base, output } => {
            let outcome = base
                .as_deref()
                .map(read_base)
                .transpose()
                .and_then(|base| list(&connect(selection)?, base.as_ref()));
            finish(cx, "job list", output, outcome)
        }
        JobCommand::Show { id, output } => {
            let outcome = connect(selection)
                .and_then(|native| read(&native, id, None))
                .and_then(|job| answer(&job));
            finish(cx, "job show", output, outcome)
        }
        JobCommand::Wait {
            id,
            timeout,
            output,
        } => {
            let outcome = until(timeout.as_deref())
                .and_then(|until| wait(&connect(selection)?, id, until, &mut std::thread::sleep))
                .and_then(|job| answer(&job));
            finish(cx, "job wait", output, outcome)
        }
        JobCommand::Cancel { id, output } => {
            let outcome = connect(selection).and_then(|native| cancel(&native, id));
            finish(cx, "job cancel", output, outcome)
        }
    }
}

/// When `--timeout` ends, counted from now.
pub(super) fn until(timeout: Option<&str>) -> Result<Option<Instant>, CliFailure> {
    Ok(timeout
        .map(parse_wait)
        .transpose()?
        .map(|timeout| Instant::now() + timeout))
}

fn answer(job: &JobRecord) -> Outcome {
    Answer::new(json!({"job": value(job)?}), line(job))
}

pub(super) fn state(job: &JobRecord) -> &'static str {
    match job.state {
        JobState::Pending => "waiting",
        JobState::Running => "running",
        JobState::Succeeded => "succeeded",
        JobState::Failed => "failed",
        JobState::Canceled => "canceled",
    }
}

/// The words for a failure code, or the code itself when it has none.
fn failure_text(code: &str) -> String {
    FailureCode::git_job_message(code)
        .map(str::to_owned)
        .or_else(|| airk_core::service::rebuild_failure_message(code))
        .unwrap_or_else(|| code.to_owned())
}

fn line(job: &JobRecord) -> String {
    let reason = match &job.outcome {
        Some(JobOutcome::Failed { code }) => format!(" ({})", failure_text(code)),
        _ => String::new(),
    };
    format!("{}  {}  {}{reason}", job.id, job.kind.code(), state(job))
}

/// `active`, waiting and queued jobs of each folder.
pub(super) fn list(
    native: &dyn Native,
    base: Option<&crate::contract::reads::ReadBase>,
) -> Outcome {
    let library = Catalog::read(native)?;
    let folders = match base {
        Some(base) => library.whole_folders(native, base)?,
        None => library
            .folders()
            .map(|index| library.entry(index))
            .collect(),
    };
    let (mut rows, mut text) = (Vec::new(), String::new());
    for folder in &folders {
        let response = native.ask(ControlMethod::Progress {
            project: folder.binding,
        })?;
        let ControlResponse::Progress {
            observation,
            pending_job,
            queued_jobs,
            queue_truncated,
            ..
        } = &response
        else {
            return Err(refusal(&response));
        };
        let active = observation
            .as_ref()
            .map(|observation| &observation.job)
            .filter(|job| job.state == JobState::Running);
        for job in active.into_iter().chain(pending_job).chain(queued_jobs) {
            text.push_str(&format!("{}: {}\n", folder.name, line(job)));
        }
        rows.push(folder.row(json!({
            "active": value(&active)?,
            "pending_job": value(pending_job)?,
            "queued_jobs": value(queued_jobs)?,
            "queue_truncated": queue_truncated,
        })));
    }
    if text.is_empty() {
        text = "No jobs are running or waiting.".into();
    }
    Answer::new(json!({"folders": rows}), text)
}

/// One job's record. A busy registry is asked again when it says so.
pub(super) fn read(
    native: &dyn Native,
    id: Sha256Digest,
    until: Option<Instant>,
) -> Result<JobRecord, CliFailure> {
    match native.ask_until(ControlMethod::Job { id }, until)? {
        ControlResponse::Job { job } => Ok(job),
        other => Err(refusal(&other)),
    }
}

/// How often a waiting command asks.
const POLL: Duration = Duration::from_millis(500);

/// Wait until the job has finished, and fail unless it succeeded. Without
/// `until` it waits as long as the job runs.
pub(super) fn wait(
    native: &dyn Native,
    id: Sha256Digest,
    until: Option<Instant>,
    pause: &mut dyn FnMut(Duration),
) -> Result<JobRecord, CliFailure> {
    let mut last = None;
    loop {
        let mut next = POLL;
        match native.ask(ControlMethod::Job { id })? {
            ControlResponse::Job { job }
                if !matches!(job.state, JobState::Pending | JobState::Running) =>
            {
                return settled(job);
            }
            ControlResponse::Job { job } => last = Some(job),
            ControlResponse::Retry(ManagementRetry { retry_after_ms, .. }) => {
                next = Duration::from_millis(retry_after_ms.get());
            }
            other => return Err(refusal(&other)),
        }
        if until.is_some_and(|until| Instant::now() + next > until) {
            let mut failure = CliFailure::new(
                ExitClass::Refused,
                CliError::new(
                    "job_wait_timeout",
                    true,
                    "The job is still running. It goes on without this command.",
                ),
            )
            .with_hint(&format!("airk job wait {id}"));
            failure.error.job_id = Some(id.to_string());
            return match last {
                Some(job) => with_job(failure, &job).and_then(Err),
                None => Err(failure),
            };
        }
        pause(next);
    }
}

fn with_job(failure: CliFailure, job: &JobRecord) -> Result<CliFailure, CliFailure> {
    Ok(failure.with_data(NativeData::document(json!({"job": value(job)?}))?))
}

/// A finished job, or the failure that a script must see.
fn settled(job: JobRecord) -> Result<JobRecord, CliFailure> {
    let (code, message) = match (&job.state, &job.outcome) {
        (JobState::Succeeded, _) => return Ok(job),
        (JobState::Canceled, _) => ("job_canceled", "The job was canceled.".to_owned()),
        (_, Some(JobOutcome::Failed { code })) if code == "source_file_in_use" => (
            "job_failed",
            "Another program is using a file that AIRK needs. Close the program, then try again."
                .to_owned(),
        ),
        (_, Some(JobOutcome::Failed { code })) => {
            let message = match failure_text(code) {
                text if text == *code => format!("The job failed: {code}."),
                text => text,
            };
            ("job_failed", message)
        }
        _ => ("job_failed", "The job failed.".to_owned()),
    };
    let mut failure = CliFailure::new(ExitClass::Refused, CliError::new(code, false, &message))
        .with_hint("airk service logs");
    failure.error.job_id = Some(job.id.to_string());
    with_job(failure, &job).and_then(Err)
}

pub(super) fn cancel(native: &dyn Native, id: Sha256Digest) -> Outcome {
    let check = format!("airk job show {id}");
    match native.change(ControlMethod::Cancel { id }, &check)? {
        ControlResponse::Job { job } => answer(&job),
        other => Err(refusal(&other)),
    }
}

#[cfg(test)]
mod tests;

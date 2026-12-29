// SPDX-License-Identifier: Apache-2.0
//! `airk index`: the state and the upkeep of indexes. Each command names its
//! folders with `--in`, and a group must hold whole folders only.
use super::{
    super::{Context, Selection, reads},
    Answer, Catalog, Folder, InScope, JsonOutput, Native, Outcome, Scope, connect, finish,
    generated, internal, job, refusal, refused,
    review::{self, Change, Edit, ReviewOptions, Step, Terminal, mint},
    sizes::{left_out_rows, limit_text},
    uncertain, value,
};
use crate::contract::{
    markdown::folder_freshness_text,
    reads::ReadBase,
    reply::{CliFailure, NativeData},
};
use airk_core::{
    catalog_management::{CatalogOperation, CatalogRequest},
    generated_files::{GeneratedFilesState, GeneratedFilesStatus},
    identity::{Incarnation, Sha256Digest},
    index_catalog::{IndexId, RemovedIndexData},
    index_freshness::{FolderFreshness, FreshnessReason, IndexFreshness},
    read_attempt::ReadAttemptBudget,
    service::{
        ControlMethod, ControlResponse, JobKind, JobRecord, JobState, ManagementRetry, RequestKey,
    },
    service_maintenance::{
        MaintenancePlan, PlanItem, PlanOutcome, PlanPage, PlanPhase, RepairOperation,
        RepairRequest, RepairSelection,
    },
    service_progress::{ProgressObservation, WorkActivity, WorkPhase, WorkProgress},
    service_resources::{
        PROJECT_RESTART_BACKOFF, PROJECT_RESTART_BACKOFF_MESSAGE, WORKER_START_EXHAUSTED,
        WORKER_START_EXHAUSTED_MESSAGE,
    },
    service_watch::{WatchBackend, WatchFailure, WatchObservation},
    size_exclusions::SizeLimit,
    source_policy::{LeftOutFolder, LeftOutForSize, largest_first},
};
use airk_ipc::agent_clients::check::IndexCause;
use clap::Subcommand;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum IndexCommand {
    /// Show what is indexed, how current it is, and what runs now.
    #[command(
        after_long_help = "After index status succeeds, AIRK takes up to one second to check for missing or renamed exclusions. Review them in Admin under Exclusions. JSON can include `missing_exclusions` and `renamed` alongside `index_status` for each affected folder."
    )]
    Status {
        #[command(flatten)]
        scope: InScope,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Index the changes in each folder. Prints the job of each.
    Refresh {
        #[command(flatten)]
        scope: InScope,
        #[command(flatten)]
        wait: WaitOptions,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Build one folder's index again from its files. The old index answers until then.
    Rebuild {
        #[command(flatten)]
        scope: InScope,
        /// Show the disk space that the rebuild needs. Rebuild nothing.
        #[arg(long, conflicts_with_all = ["wait", "timeout"])]
        preview: bool,
        #[command(flatten)]
        wait: WaitOptions,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Stop indexing until it is resumed. Reads keep working.
    Pause {
        #[command(flatten)]
        scope: InScope,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Resume indexing.
    Resume {
        #[command(flatten)]
        scope: InScope,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Delete the stored index and the usage counts of a removed folder. Your files stay.
    Purge(PurgeIndex),
    /// Keep one folder's index current after edits, or stop doing so.
    Watch {
        #[arg(value_parser = ["on", "off"])]
        state: String,
        #[command(flatten)]
        scope: InScope,
        #[command(flatten)]
        output: JsonOutput,
    },
}

#[derive(clap::Args)]
pub(in crate::cli) struct PurgeIndex {
    /// The removed folder: its stable ID, or a name that no other removed folder has.
    #[arg(long = "in", value_name = "REMOVED-FOLDER")]
    folder: String,
    #[command(flatten)]
    review: ReviewOptions,
    #[command(flatten)]
    output: JsonOutput,
}

#[derive(Clone, Debug, Default, clap::Args)]
pub(in crate::cli) struct WaitOptions {
    /// Wait until the work has finished. Failed work exits 1.
    #[arg(long)]
    wait: bool,
    /// Stop waiting after this time, such as 30s, 10m or 2h. The work goes on.
    #[arg(long, value_name = "DURATION", requires = "wait")]
    timeout: Option<String>,
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: IndexCommand) -> u8 {
    let mut pause = std::thread::sleep;
    match command {
        IndexCommand::Status { scope, output } => {
            let outcome = scope.parse().and_then(|base| {
                let attempt = reads::attempt(cx, STATUS_TOOL)?;
                let native = connect(selection)?;
                let catalog = Catalog::read(&native)?;
                let folders = catalog.whole_folders(&native, &base)?;
                let ordinary = status(&native, &folders, &attempt)?;
                super::missing_exclusions::add_to_status(&native, &catalog, &folders, ordinary)
            });
            finish(cx, "index status", output, outcome)
        }
        IndexCommand::Refresh {
            scope,
            wait,
            output,
        } => {
            let outcome = scope.parse().and_then(|base| {
                let until = job::until(wait.timeout.as_deref())?;
                let native = connect(selection)?;
                let folders = Catalog::read(&native)?.whole_folders(&native, &base)?;
                let mut make_attempt = || reads::attempt(cx, STATUS_TOOL);
                refresh_with_status(
                    &native,
                    &folders,
                    wait.wait.then_some(until),
                    wait.wait.then_some(
                        &mut make_attempt
                            as &mut dyn FnMut() -> Result<ReadAttemptBudget, CliFailure>,
                    ),
                    &mut pause,
                )
            });
            finish(cx, "index refresh", output, outcome)
        }
        IndexCommand::Rebuild {
            scope,
            preview,
            wait,
            output,
        } => {
            let outcome = scope.parse().and_then(|base| {
                let until = job::until(wait.timeout.as_deref())?;
                let native = connect(selection)?;
                let folder = one(&Catalog::read(&native)?, &base)?;
                if preview {
                    return preview_rebuild(&native, &folder, &mut pause);
                }
                rebuild(&native, &folder, wait.wait.then_some(until), &mut pause)
            });
            finish(cx, "index rebuild", output, outcome)
        }
        IndexCommand::Purge(command) => {
            let output = command.output;
            let outcome = purge(cx, selection, &command);
            finish(cx, "index purge", output, outcome)
        }
        IndexCommand::Pause { scope, output } => {
            let outcome = scope
                .parse()
                .and_then(|base| set_paused(&connect(selection)?, &base, true));
            finish(cx, "index pause", output, outcome)
        }
        IndexCommand::Resume { scope, output } => {
            let outcome = scope
                .parse()
                .and_then(|base| set_paused(&connect(selection)?, &base, false));
            finish(cx, "index resume", output, outcome)
        }
        IndexCommand::Watch {
            state,
            scope,
            output,
        } => {
            let outcome = scope.parse().and_then(|base| {
                let native = connect(selection)?;
                let folder = one(&Catalog::read(&native)?, &base)?;
                set_watch(&native, &folder, state == "on")
            });
            finish(cx, "index watch", output, outcome)
        }
    }
}

/// The one folder a command acts on.
fn one(library: &Catalog, base: &ReadBase) -> Result<Folder, CliFailure> {
    match library.scope(base)? {
        Scope::Folder(folder) => Ok(library.entry(folder)),
        Scope::Group(group) => Err(CliFailure::usage(
            "folder_required",
            &format!(
                "This command changes one folder, and {:?} is a group.",
                group.name
            ),
        )
        .with_hint(&format!("airk group show {}", group.id))),
    }
}

pub(super) use airk_core::read_attempt::INDEX_STATUS_OPERATION as STATUS_TOOL;

/// Whether the last scan stopped because the folder is over a size limit.
/// Admin reads the same two fields in the same order.
fn stopped_for_size(status: &Value) -> bool {
    ["/freshness/failure", "/index_error/code"]
        .iter()
        .find_map(|field| status.pointer(field).and_then(Value::as_str))
        == Some("source_limit_exceeded")
}

/// [`stopped_for_size`] of a folder whose status is not read yet. A status that
/// AIRK cannot read now says nothing about the size.
pub(super) fn is_over_a_size_limit(native: &dyn Native, folder: &Folder) -> bool {
    crate::cli::reads::own_attempt(STATUS_TOOL)
        .and_then(|attempt| index_status(native, folder, &attempt))
        .is_ok_and(|status| stopped_for_size(&status))
}

/// Whether the index of `folder` leaves generated files out. An index that says
/// nothing about it was made by an earlier version, and AIRK found none in it.
pub(super) fn generated_files_state(
    native: &dyn Native,
    folder: &Folder,
) -> Result<GeneratedFilesState, CliFailure> {
    let attempt = crate::cli::reads::own_attempt(STATUS_TOOL)?;
    let status = index_status(native, folder, &attempt)?;
    Ok(generated_files(&status).map_or(GeneratedFilesState::Suggested, |status| status.state))
}

fn generated_files(status: &Value) -> Option<GeneratedFilesStatus> {
    serde_json::from_value(status["generated_files"].clone()).ok()
}

/// The unchanged `airk.index.status/3` document of one folder.
fn index_status(
    native: &dyn Native,
    folder: &Folder,
    attempt: &ReadAttemptBudget,
) -> Result<Value, CliFailure> {
    let response = native.ask(ControlMethod::IndexStatus {
        project: folder.binding,
        read_attempt: *attempt,
    })?;
    let result = match response {
        ControlResponse::ToolResult { result } => result,
        ControlResponse::Retry(retry)
            if airk_core::catalog_management::catalog_read_retry_message(&retry.code).is_some()
                || retry.code == "catalog_clock_pending"
                || retry.code == PROJECT_RESTART_BACKOFF =>
        {
            return Err(refusal(&ControlResponse::Retry(retry)));
        }
        ControlResponse::Retry(retry) if retry.code != "registry_busy" => {
            let mut failure = refused(
                &retry.code,
                &format!("The index of {} is busy. Try again soon.", folder.name),
            );
            failure.error.retryable = true;
            failure.error.retry_after_ms = Some(retry.retry_after_ms.get());
            return Err(failure);
        }
        ControlResponse::Failure { code } if code == WORKER_START_EXHAUSTED => {
            return Err(status_unavailable(folder, &code));
        }
        response => return Err(refusal(&response)),
    };
    let body = match result.get("structuredContent") {
        Some(body) if body.is_object() => body.clone(),
        _ => result
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or(Value::Null),
    };
    if result["isError"] == true {
        let error = body
            .get("error")
            .filter(|error| error.is_object())
            .unwrap_or(&body);
        let code = error["code"].as_str().unwrap_or("index_status_unavailable");
        let code = code.to_ascii_lowercase();
        let mut failure = status_unavailable(folder, &code);
        // A busy index says so itself, with the time to wait.
        if code != WORKER_START_EXHAUSTED && error["retryable"] == true {
            failure.error.retryable = true;
            failure.error.retry_after_ms = error["retry_after_ms"].as_u64();
            if code != PROJECT_RESTART_BACKOFF {
                failure.error.message = match error["resident_limit"]
                    .as_u64()
                    .and_then(|limit| usize::try_from(limit).ok())
                {
                    Some(limit) => airk_core::service_resources::resident_capacity_message(limit),
                    None => format!("The index of {} is busy. Try again soon.", folder.name),
                };
            }
        }
        return Err(failure);
    }
    if !body.is_object() {
        return Err(internal(
            "The service's index status was not a JSON object.",
        ));
    }
    Ok(body)
}

/// Why a folder gave no evidence, for `airk mcp test`. `None` when neither its
/// index nor its jobs explain it.
pub(super) fn cause(
    native: &dyn Native,
    folder: &Folder,
    attempt: &ReadAttemptBudget,
) -> Option<IndexCause> {
    let project = folder.binding;
    if let Ok(ControlResponse::Progress {
        observation,
        pending_job,
        queued_jobs,
        ..
    }) = native.ask(ControlMethod::Progress { project })
        && (pending_job.is_some()
            || !queued_jobs.is_empty()
            || observation.is_some_and(|observation| {
                matches!(observation.job.state, JobState::Pending | JobState::Running)
            }))
    {
        return Some(IndexCause::Pending);
    }
    let status = index_status(native, folder, attempt).ok()?;
    let freshness: FolderFreshness = serde_json::from_value(status["freshness"].clone()).ok()?;
    (freshness.reason == Some(FreshnessReason::NeverIndexed)).then_some(IndexCause::Missing)
}

fn status_unavailable(folder: &Folder, code: &str) -> CliFailure {
    if code == PROJECT_RESTART_BACKOFF {
        return refused(code, PROJECT_RESTART_BACKOFF_MESSAGE);
    }
    let mut message = format!("The index status of {} is not available.", folder.name);
    if code == WORKER_START_EXHAUSTED {
        message.push(' ');
        message.push_str(WORKER_START_EXHAUSTED_MESSAGE);
    }
    refused(code, &message)
}

/// Index, progress and watch state of each folder. An applying policy leaves
/// an advisory in its own row when the command reads several folders.
pub(super) fn status(
    native: &dyn Native,
    folders: &[Folder],
    attempt: &ReadAttemptBudget,
) -> Outcome {
    let (mut rows, mut text) = (Vec::new(), String::new());
    for folder in folders {
        match status_row(native, folder, attempt) {
            Ok((row, line)) => {
                rows.push(row);
                text.push_str(&line);
            }
            Err(failure)
                if folders.len() > 1
                    && failure.error.code
                        == airk_core::catalog_management::POLICY_APPLYING_READ_CODE =>
            {
                text.push_str(&format!("{}: {}\n", folder.name, failure.error.message));
                rows.push(folder.row(json!({"error": value(&failure.error)?})));
            }
            Err(failure) => return Err(keep(failure, rows)),
        }
    }
    Answer::new(json!({"folders": rows}), text)
}

/// A failure that keeps the folders finished before it.
fn keep(failure: CliFailure, rows: Vec<Value>) -> CliFailure {
    if rows.is_empty() {
        return failure;
    }
    match NativeData::document(json!({"folders": rows})) {
        Ok(data) => failure.with_data(data),
        Err(failure) => failure,
    }
}

/// What watching adds to the status of a folder. The status and the watch
/// state are two reads, so neither proves the system or the time of the other.
/// `updating` is false while the folder is paused or its index has a problem.
fn watch_note(
    watch: &WatchObservation,
    freshness: Option<&FolderFreshness>,
    updating: bool,
    working: bool,
) -> Option<String> {
    if !watch.enabled {
        return None;
    }
    let limited = |fact: &str| {
        let checks = if updating {
            " AIRK checks it from time to time."
        } else {
            ""
        };
        Some(format!("{fact}{checks}"))
    };
    if matches!(
        watch.failure,
        Some(
            WatchFailure::RootLimit
                | WatchFailure::ProjectDirectoryLimit
                | WatchFailure::GlobalDirectoryLimit
                | WatchFailure::ProjectPathBytesLimit
                | WatchFailure::GlobalPathBytesLimit
                | WatchFailure::ScanEntryLimit
                | WatchFailure::DepthLimit
                | WatchFailure::PathLengthLimit
        )
    ) {
        return limited("AIRK cannot watch all of this folder because it is over a watch limit.");
    }
    if watch.backend == WatchBackend::PeriodicFallback {
        return limited("AIRK cannot watch all of this folder right now.");
    }
    // The watcher reports no failure, but the last check could not account for
    // every later change.
    let unproved = freshness.is_some_and(|folder| {
        folder.reason == Some(FreshnessReason::Polled) && folder.state != IndexFreshness::Current
    });
    (updating && unproved && watch.backend == WatchBackend::Native && watch.failure.is_none())
        .then(|| {
            format!(
                "AIRK updates this folder when files change, but it cannot confirm that it saw every change.{}",
                if working { "" } else { " Refresh this folder to be sure." }
            )
        })
}

fn status_row(
    native: &dyn Native,
    folder: &Folder,
    attempt: &ReadAttemptBudget,
) -> Result<(Value, String), CliFailure> {
    let status = index_status(native, folder, attempt)?;
    let project = folder.binding;
    let progress = native.ask(ControlMethod::Progress { project })?;
    let ControlResponse::Progress {
        observation,
        pending_job,
        queued_jobs,
        project_paused,
        ..
    } = &progress
    else {
        return Err(refusal(&progress));
    };
    let response = native.ask(ControlMethod::Watch { project })?;
    let ControlResponse::Watch {
        observation: watch, ..
    } = &response
    else {
        return Err(refusal(&response));
    };
    let word = |pointer: &str| {
        status
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .replace('_', " ")
    };
    // The same words as in the replies to reads, with the changed files.
    let parsed_freshness =
        serde_json::from_value::<FolderFreshness>(status["freshness"].clone()).ok();
    let freshness = parsed_freshness.clone().map_or_else(
        || word("/freshness/state"),
        |mut folder| {
            // Watching was turned on after this status was read.
            if watch.enabled && folder.reason == Some(FreshnessReason::Unwatched) {
                folder.reason = Some(FreshnessReason::Polled);
            }
            folder_freshness_text(&folder)
        },
    );
    let fresh_observation = observation.as_deref().filter(|obs| {
        obs.worker.fencing_generation == obs.current_fencing_generation
            && obs.job.fencing_generation == obs.worker.fencing_generation
    });
    let running_observation = fresh_observation.filter(|obs| obs.job.state == JobState::Running);
    let removal_pending = status
        .pointer("/source_policy/removal_pending")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let available = status["index_state"].as_str() == Some("available");
    let has_index = available
        || status.get("publication").is_some_and(|v| !v.is_null())
        || status
            .get("files")
            .and_then(Value::as_u64)
            .is_some_and(|n| n > 0);
    let partial_index = available
        && parsed_freshness
            .as_ref()
            .is_some_and(|folder| folder.reason == Some(FreshnessReason::NeverIndexed));
    let freshness_refreshing = parsed_freshness
        .as_ref()
        .is_some_and(|folder| folder.state == IndexFreshness::Refreshing);
    let policy_blocked = !available
        && (status.pointer("/index_error/code").and_then(Value::as_str)
            == Some("source_policy_unavailable")
            || removal_pending);
    enum PolicyState {
        NotBlocked,
        Running(JobRecord),
        Waiting(JobRecord),
        Failed(JobRecord, bool),
        Unknown,
    }
    let policy_state = if policy_blocked {
        match native.ask(ControlMethod::CatalogPolicyStatus {
            index_id: folder.id,
        }) {
            Ok(ControlResponse::CatalogPolicyStatus { snapshot, job, .. }) => match job {
                Some(j) if j.state == JobState::Running => PolicyState::Running(j),
                Some(j) if j.state == JobState::Pending => PolicyState::Waiting(j),
                Some(j)
                    if matches!(j.state, JobState::Failed | JobState::Canceled)
                        && snapshot
                            .as_ref()
                            .is_some_and(|snap| snap.application.is_none()) =>
                {
                    let has_deny = snapshot
                        .as_ref()
                        .is_some_and(|snap| !snap.policy.denies.is_empty());
                    PolicyState::Failed(j, has_deny)
                }
                _ => PolicyState::Unknown,
            },
            _ => PolicyState::Unknown,
        }
    } else {
        PolicyState::NotBlocked
    };
    let index_line = match &policy_state {
        PolicyState::Running(_) => "unavailable (applying an exclusion)".into(),
        PolicyState::Waiting(_) => "unavailable (waiting to apply an exclusion)".into(),
        PolicyState::Failed(_, true) => "unavailable (AIRK could not finish applying the exclusions of this folder. Refresh the folder to try again, or remove the exclusion in Admin Exclusions.)".into(),
        PolicyState::Failed(_, false) => "unavailable (AIRK could not finish applying the exclusions of this folder. Refresh the folder to try again.)".into(),
        PolicyState::Unknown => "unavailable (exclusion status unknown)".into(),
        PolicyState::NotBlocked => {
            let problem = &status["index_error"];
            let code = problem["code"].as_str().unwrap_or_default();
            let rebuild_message = if code == "source_unavailable" && problem["retryable"] == true {
                problem["message"].as_str().map(str::to_owned)
            } else {
                airk_core::service::rebuild_failure_message(code)
            };
            if let Some(message) = rebuild_message {
                format!("unavailable ({message})")
            } else if let Some(obs) = running_observation {
                let activity = cli_job_activity(
                    obs.job.kind,
                    obs.progress.work.or(obs.job.work),
                    obs.progress.activity,
                    removal_pending,
                );
                let is_indexing = obs.progress.work.or(obs.job.work).map_or(
                    matches!(
                        obs.job.kind,
                        JobKind::Index | JobKind::Reconcile | JobKind::Rebuild
                    ),
                    |w| w == airk_core::service_progress::JobWork::Indexing,
                );
                if partial_index {
                    if is_indexing {
                        "partial index (first full pass in progress)".into()
                    } else {
                        format!("partial index ({activity})")
                    }
                } else if available {
                    format!("available ({activity})")
                } else if has_index {
                    format!("unavailable ({activity})")
                } else {
                    format!("none yet ({activity})")
                }
            } else if partial_index && freshness_refreshing {
                "partial index (first full pass in progress)".into()
            } else if partial_index {
                match status.pointer("/freshness/failure").and_then(Value::as_str) {
                    Some(failure) => format!(
                        "partial index (first full pass failed: {})",
                        failure.replace('_', " ")
                    ),
                    None => "partial index (first full pass did not finish)".into(),
                }
            } else {
                word("/discovery_readiness/state")
            }
        }
    };
    let mut line = format!(
        "{}\n  Files: {}\n  Freshness: {}\n  Index: {}\n  Watching: {}\n",
        folder.name,
        status["files"]
            .as_u64()
            .map_or_else(|| "unknown".into(), |files| files.to_string()),
        freshness,
        index_line,
        if watch.enabled { "on" } else { "off" },
    );
    let updating = *project_paused != Some(true)
        && !removal_pending
        && !status["index_error"]["code"].is_string()
        && parsed_freshness.as_ref().is_none_or(|folder| {
            folder.failure.is_none() && folder.reason != Some(FreshnessReason::ReconciliationFailed)
        });
    let working = running_observation.is_some() || pending_job.is_some() || !queued_jobs.is_empty();
    if let Some(note) = watch_note(watch, parsed_freshness.as_ref(), updating, working) {
        line.push_str(&format!("  {note}\n"));
    }
    if *project_paused == Some(true) {
        line.push_str("  Indexing: paused\n");
    }
    if let Ok(left_out) = serde_json::from_value(status["left_out_for_size"].clone()) {
        line.push_str(&left_out_text(native, folder.id, left_out));
    }
    if let Some(generated) = generated_files(&status) {
        line.push_str(&generated::status_text(folder.id, &generated));
    }
    if running_observation.is_none() && stopped_for_size(&status) {
        line.push_str(&format!(
            "  Size: the last indexing stopped because this folder is over a size limit. If AIRK cannot leave out enough subfolders by itself, leave out files or folders: airk folder edit {} --exclude <path> --preview
",
            folder.id
        ));
    }
    match &policy_state {
        PolicyState::Running(pj) => {
            if let Some(obs) = running_observation.filter(|obs| obs.job.id == pj.id) {
                line.push_str(&format!(
                    "  Job: {} {} ({})\n",
                    obs.job.id,
                    job::state(&obs.job),
                    cli_progress_detail(obs, removal_pending)
                ));
            } else {
                line.push_str(&format!(
                    "  Job: {} {} (applying an exclusion)\n",
                    pj.id,
                    job::state(pj)
                ));
            }
        }
        PolicyState::Waiting(pj) => {
            line.push_str(&format!(
                "  Job: {} {} (waiting: applying an exclusion)\n",
                pj.id,
                job::state(pj)
            ));
        }
        PolicyState::Failed(pj, _) => {
            line.push_str(&format!("  Job: {} {}\n", pj.id, job::state(pj)));
        }
        PolicyState::Unknown => {}
        PolicyState::NotBlocked => {
            if *project_paused == Some(true) {
                if let Some(obs) = running_observation {
                    line.push_str(&format!(
                        "  Job: {} {} ({})\n",
                        obs.job.id,
                        job::state(&obs.job),
                        cli_progress_detail(obs, removal_pending)
                    ));
                }
            } else if let Some(observation) = observation.as_deref() {
                let generation_matches = observation.worker.fencing_generation
                    == observation.current_fencing_generation
                    && observation.job.fencing_generation == observation.worker.fencing_generation;
                if matches!(observation.job.state, JobState::Running | JobState::Pending) {
                    if generation_matches {
                        line.push_str(&format!(
                            "  Job: {} {} ({})\n",
                            observation.job.id,
                            job::state(&observation.job),
                            cli_progress_detail(observation, removal_pending)
                        ));
                    }
                } else {
                    line.push_str(&format!(
                        "  Job: {} {}\n",
                        observation.job.id,
                        job::state(&observation.job)
                    ));
                }
            }
        }
    }
    if !queued_jobs.is_empty() {
        line.push_str(&format!("  Waiting jobs: {}\n", queued_jobs.len()));
    }
    if status
        .pointer("/source_policy/application/physical_cleanup_pending")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let cleanup_error = status
            .pointer("/source_policy/application/cleanup_error")
            .and_then(Value::as_str);
        let is_cleanup_job = |job: &JobRecord| {
            job.work == Some(airk_core::service_progress::JobWork::CleaningUp)
                || job.kind == JobKind::Maintain
                || (job.work == Some(airk_core::service_progress::JobWork::ApplyingExclusion)
                    && job.state == JobState::Succeeded)
        };
        let cleanup_retrying = observation
            .as_deref()
            .filter(|obs| is_cleanup_job(&obs.job))
            .and_then(|obs| obs.job.retry)
            .or_else(|| {
                pending_job
                    .as_ref()
                    .filter(|job| is_cleanup_job(job))
                    .and_then(|job| job.retry)
            })
            .or_else(|| {
                queued_jobs
                    .iter()
                    .find(|job| is_cleanup_job(job))
                    .and_then(|job| job.retry)
            })
            == Some(airk_core::service_progress::JobRetry::Automatic);
        match (cleanup_error, cleanup_retrying) {
            (Some(_), true) => line.push_str(
                "  Cleanup: pending (cleanup of excluded data will retry automatically)\n",
            ),
            (Some(_), false) => {
                line.push_str("  Cleanup: pending (cleanup of excluded data did not finish yet)\n")
            }
            (None, _) => line.push_str("  Cleanup: pending (excluded data cleanup remaining)\n"),
        }
    }
    if let Some(code) = status.pointer("/freshness/failure").and_then(Value::as_str) {
        let guidance = if code == "source_file_in_use" {
            Some(
                "Another program is using a file that AIRK needs. Close the program, then try again.",
            )
        } else {
            airk_core::index_freshness::FailureCode::of_job(code).git_message()
        };
        if let Some(guidance) = guidance {
            line.push_str(&format!("  Failure: {guidance}\n"));
        }
    }
    append_omissions(
        &mut line,
        status.get("omissions"),
        Some(watch.enabled && *project_paused != Some(true) && !watch.automatic_retry_canceled),
    );
    let row = folder.row(json!({
        "index_status": status, "progress": value(&progress)?, "watch": value(watch)?,
    }));
    Ok((row, line))
}

/// Which folders AIRK left out because the index was over a size limit, and how
/// to choose others. The status lists only the largest, so a longer list comes
/// from the exclusions of the index.
fn left_out_text(native: &dyn Native, index: IndexId, status: LeftOutForSize) -> String {
    let mut folders = status.folders;
    if status.truncated
        && let Ok(ControlResponse::CatalogPolicyStatus {
            snapshot: Some(snapshot),
            ..
        }) = native.ask(ControlMethod::CatalogPolicyStatus { index_id: index })
    {
        let policy = &snapshot.policy;
        folders = largest_first(&policy.denies)
            .into_iter()
            .filter_map(|rule| LeftOutFolder::of(policy, rule))
            .collect();
    }
    let mut text = String::new();
    for limit in SizeLimit::ALL {
        let over: Vec<_> = folders
            .iter()
            .filter(|folder| folder.limit == limit)
            .collect();
        let Some(first) = over.first() else {
            continue;
        };
        text.push_str(&format!(
            "  Left out because the folder is over the limit of {}:\n{}",
            limit_text(limit, first.allowed),
            left_out_rows(over)
        ));
    }
    let unnamed = status.total.saturating_sub(folders.len() as u64);
    if unnamed > 0 {
        text.push_str(&format!("    and {unnamed} more\n"));
    }
    text.push_str(&format!(
        "    To leave out something else: airk folder edit {index} --replace-size-exclusion <directory> --exclude <path> --preview\n"
    ));
    text
}

fn format_count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn files_word(value: u64) -> String {
    format!(
        "{} {}",
        format_count(value),
        if value == 1 { "file" } else { "files" }
    )
}

fn append_omissions(out: &mut String, omissions: Option<&Value>, auto_retry: Option<bool>) {
    let Some(report) = omissions.and_then(Value::as_object) else {
        return;
    };
    let Some(files) = report.get("files").and_then(Value::as_u64) else {
        return;
    };
    let Some(raw_formats) = report.get("formats").and_then(Value::as_array) else {
        return;
    };
    let mut formats = Vec::with_capacity(raw_formats.len());
    for entry in raw_formats {
        let Some(row) = entry.as_object() else {
            return;
        };
        let Some(extension) = row.get("extension").and_then(Value::as_str) else {
            return;
        };
        let Some(held) = row.get("files").and_then(Value::as_u64) else {
            return;
        };
        let paths: Vec<String> = row
            .get("paths")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|path| !path.is_empty())
                    .map(crate::contract::literal::literal)
                    .collect()
            })
            .unwrap_or_default();
        formats.push((extension, held, paths));
    }
    let withheld_folders: Vec<String> = report
        .get("withheld_folders")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|path| !path.is_empty())
                .map(|path| {
                    if path == "." {
                        "The whole folder".to_owned()
                    } else {
                        crate::contract::literal::literal(path)
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let truncated = report
        .get("truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let unexamined = report
        .get("unexamined_roots")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let in_use = report.get("in_use_files").and_then(Value::as_object);
    let skipped_links = report.get("skipped_links").and_then(Value::as_object);
    if files == 0
        && withheld_folders.is_empty()
        && !truncated
        && unexamined == 0
        && in_use.is_none()
        && skipped_links.is_none()
    {
        return;
    }

    if files > 0 {
        let is_binary = |ext: &str| airk_core::omitted_files::is_known_binary_extension(ext);
        let has_possible_text = formats.iter().any(|(ext, _, _)| !is_binary(ext));
        let has_known_binary = formats.iter().any(|(ext, _, _)| is_binary(ext));
        let summary = if has_possible_text && !has_known_binary {
            if files == 1 {
                "1 file could not be read as UTF-8 text.".to_owned()
            } else {
                format!(
                    "{} files could not be read as UTF-8 text.",
                    format_count(files)
                )
            }
        } else if has_possible_text && has_known_binary {
            format!(
                "{} files could not be read as UTF-8 text or have formats that AIRK cannot read as text.",
                format_count(files)
            )
        } else if files == 1 {
            "1 file has a format that AIRK cannot read as text.".to_owned()
        } else {
            format!(
                "{} files have formats that AIRK cannot read as text.",
                format_count(files)
            )
        };
        out.push_str(&format!("  Left out: {summary}\n"));
        for (extension, held, paths) in &formats {
            let name = if extension.is_empty() {
                "Other files".to_owned()
            } else {
                format!(".{}", crate::contract::literal::literal(extension))
            };
            let examples = if paths.is_empty() {
                String::new()
            } else {
                let joiner = if (paths.len() as u64) < *held {
                    ", such as "
                } else {
                    ", "
                };
                format!("{joiner}{}", paths.join(", "))
            };
            out.push_str(&format!("    {name}: {}{examples}\n", files_word(*held)));
        }
        if has_possible_text {
            if files == 1 {
                out.push_str(
                    "    If this is a text file, save it as UTF-8 and refresh so AIRK can index it.\n",
                );
            } else {
                out.push_str(
                    "    If these are text files, save them as UTF-8 and refresh so AIRK can index them.\n",
                );
            }
        }
    } else if !withheld_folders.is_empty() || truncated || unexamined > 0 {
        out.push_str("  Left out:\n");
    }
    if !withheld_folders.is_empty() {
        out.push_str(&format!(
            "    Folders left out because their ignore rules could not be read: {}\n",
            withheld_folders.join(", ")
        ));
    }
    if truncated {
        out.push_str("    More is left out than this list shows.\n");
    }
    if unexamined > 0 {
        if unexamined == 1 {
            out.push_str("    AIRK has not finished checking one of its folders.\n");
        } else {
            out.push_str(&format!(
                "    AIRK has not finished checking {} of its folders.\n",
                format_count(unexamined)
            ));
        }
    }
    if let Some(in_use) = in_use {
        append_in_use_files(out, in_use, auto_retry);
    }
    if let Some(skipped_links) = skipped_links {
        append_skipped_links(out, skipped_links);
    }
}

fn append_skipped_links(out: &mut String, skipped: &serde_json::Map<String, Value>) {
    let Some(total) = skipped
        .get("total")
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
    else {
        return;
    };
    let folders = skipped
        .get("directories")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let files = skipped.get("files").and_then(Value::as_u64).unwrap_or(0);
    let other = skipped
        .get("other")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| total.saturating_sub(folders.saturating_add(files)));
    let truncated = skipped
        .get("truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let paths: Vec<String> = skipped
        .get("paths")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|path| !path.is_empty())
                .map(crate::contract::literal::literal)
                .collect()
        })
        .unwrap_or_default();
    let sentence = if folders == total && files == 0 && other == 0 {
        if total == 1 {
            "1 link to a folder was skipped.".to_owned()
        } else {
            format!("{} links to folders were skipped.", format_count(total))
        }
    } else if files == total && folders == 0 && other == 0 {
        if total == 1 {
            "1 link to a file was skipped.".to_owned()
        } else {
            format!("{} links to files were skipped.", format_count(total))
        }
    } else if folders == 0 && files == 0 {
        if total == 1 {
            "1 link was skipped.".to_owned()
        } else {
            format!("{} links were skipped.", format_count(total))
        }
    } else {
        let mut parts = Vec::new();
        if folders > 0 {
            parts.push(if folders == 1 {
                "1 to a folder".to_owned()
            } else {
                format!("{} to folders", format_count(folders))
            });
        }
        if files > 0 {
            parts.push(if files == 1 {
                "1 to a file".to_owned()
            } else {
                format!("{} to files", format_count(files))
            });
        }
        if other > 0 {
            parts.push(format!("{} other", format_count(other)));
        }
        format!(
            "{} links were skipped: {}.",
            format_count(total),
            parts.join(", ")
        )
    };
    out.push_str(&format!(
        "  Skipped links: AIRK does not follow links. {sentence}\n"
    ));
    if !paths.is_empty() {
        let label = if (paths.len() as u64) < total || truncated {
            "Links, such as"
        } else if paths.len() == 1 {
            "Link"
        } else {
            "Links"
        };
        out.push_str(&format!("    {label}: {}\n", paths.join(", ")));
    }
    if truncated {
        out.push_str("    More links were skipped than this list shows.\n");
    }
    out.push_str("    Links to files that are indexed here anyway do not affect searches.\n");
}

fn append_in_use_files(
    out: &mut String,
    in_use: &serde_json::Map<String, Value>,
    auto_retry: Option<bool>,
) {
    let Some(total) = in_use
        .get("total")
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
    else {
        return;
    };
    let stale = in_use.get("stale").and_then(Value::as_u64).unwrap_or(0);
    let missing = in_use.get("missing").and_then(Value::as_u64).unwrap_or(0);
    let truncated = in_use
        .get("truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let paths: Vec<String> = in_use
        .get("files")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|entry| entry.get("path").and_then(Value::as_str))
                .filter(|path| !path.is_empty())
                .map(crate::contract::literal::literal)
                .collect()
        })
        .unwrap_or_default();
    let detail = match (stale, missing) {
        (s, 0) if s > 0 => "kept earlier content may be out of date".to_owned(),
        (0, m) if m > 0 => "not indexed yet".to_owned(),
        (s, m) => format!(
            "{} with kept earlier content that may be out of date, {} not indexed yet",
            format_count(s),
            format_count(m)
        ),
    };
    let next_step = match auto_retry {
        Some(true) => "AIRK will retry automatically.",
        Some(false) => "Refresh the folder after you close the program.",
        None => {
            "Refresh the folder after you close the program, or wait for the next automatic check if watching is on."
        }
    };
    out.push_str(&format!(
        "  In use by another program: {} ({detail}). {next_step}\n",
        files_word(total)
    ));
    if !paths.is_empty() {
        let label = if (paths.len() as u64) < total || truncated {
            "Files, such as"
        } else if paths.len() == 1 {
            "File"
        } else {
            "Files"
        };
        out.push_str(&format!("    {label}: {}\n", paths.join(", ")));
    }
    if truncated {
        out.push_str("    More files are in use than this list shows.\n");
    }
}

const NO_PROGRESS_THRESHOLD_MS: u64 = 30_000;

fn format_cli_duration(ms: u64) -> String {
    let secs = ms / 1_000;
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3_600 {
        let mins = secs / 60;
        let rem = secs % 60;
        if rem == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m {rem}s")
        }
    } else {
        let hours = secs / 3_600;
        let mins = (secs % 3_600) / 60;
        if mins == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {mins}m")
        }
    }
}

fn cli_job_activity(
    kind: JobKind,
    work: Option<airk_core::service_progress::JobWork>,
    activity: Option<WorkActivity>,
    removal_pending: bool,
) -> &'static str {
    use airk_core::service_progress::JobWork;
    if let Some(work) = work {
        return match work {
            JobWork::Indexing => "indexing in progress",
            JobWork::ApplyingExclusion => "applying an exclusion",
            JobWork::FolderSettings => "updating folder settings",
            JobWork::Checking => "checking the index",
            JobWork::CleaningUp => "cleaning up",
            JobWork::Recovering => "recovering the index",
        };
    }
    match kind {
        JobKind::Configure
            if activity == Some(WorkActivity::ApplyingExclusion) || removal_pending =>
        {
            "applying an exclusion"
        }
        JobKind::Configure => "updating folder settings",
        JobKind::Index | JobKind::Reconcile | JobKind::Rebuild => "indexing in progress",
        JobKind::Verify | JobKind::Inspect | JobKind::PlanInspect => "checking the index",
        JobKind::Maintain => "cleaning up",
        JobKind::Recover => "recovering the index",
        JobKind::Repair => "repairing the index",
    }
}

fn cli_step_text(kind: JobKind, progress: &WorkProgress, removal_pending: bool) -> String {
    use airk_core::service_progress::{JobWork, ProgressUnit};
    let plural = |n: u64, singular: &str, plural_word: &str| {
        if n == 1 {
            format!("1 {singular}")
        } else {
            format!("{n} {plural_word}")
        }
    };
    let exclusion = progress.work == Some(JobWork::ApplyingExclusion)
        || (progress.work.is_none()
            && kind == JobKind::Configure
            && (progress.activity == Some(WorkActivity::ApplyingExclusion) || removal_pending));
    if exclusion {
        return match progress.phase {
            WorkPhase::Preparing => match progress.total_files.filter(|total| *total > 0) {
                Some(total) => format!(
                    "applying an exclusion: {} of {total} excluded files processed",
                    progress.prepared_changes
                ),
                None if progress.prepared_changes > 0 => format!(
                    "applying an exclusion: {} processed",
                    plural(progress.prepared_changes, "excluded file", "excluded files")
                ),
                None => "applying an exclusion: checking indexed files".into(),
            },
            WorkPhase::Publishing => match progress.total_files.filter(|total| *total > 0) {
                Some(total) if progress.committed_changes > 0 => format!(
                    "applying an exclusion: {} of {total} excluded files removed",
                    progress.committed_changes
                ),
                _ if progress.committed_changes > 0 => format!(
                    "applying an exclusion: {} removed",
                    plural(
                        progress.committed_changes,
                        "excluded file",
                        "excluded files"
                    )
                ),
                _ => "applying an exclusion: saving the index".into(),
            },
            WorkPhase::Retiring => {
                if progress.verified_objects > 0 {
                    if progress.unit == Some(ProgressUnit::ObjectsChecked) {
                        format!(
                            "cleaning up: {} checked",
                            plural(progress.verified_objects, "object", "objects")
                        )
                    } else {
                        format!(
                            "cleaning up: {} cleaned up",
                            plural(progress.verified_objects, "file", "files")
                        )
                    }
                } else {
                    "cleaning up".into()
                }
            }
            WorkPhase::Finished => "finishing exclusion".into(),
            _ => "applying an exclusion".into(),
        };
    }
    if progress.work == Some(JobWork::FolderSettings)
        || (progress.work.is_none() && kind == JobKind::Configure)
    {
        return match progress.phase {
            WorkPhase::Retiring => "cleaning up".into(),
            _ => "updating folder settings".into(),
        };
    }
    if progress.work == Some(JobWork::Checking)
        || (progress.work.is_none()
            && matches!(
                kind,
                JobKind::Verify | JobKind::Inspect | JobKind::PlanInspect
            ))
    {
        return if progress.unit == Some(ProgressUnit::ObjectsChecked) {
            if matches!(kind, JobKind::Inspect | JobKind::PlanInspect) {
                if progress.verified_objects > 0 {
                    format!(
                        "checking the index: {} checked",
                        plural(progress.verified_objects, "object", "objects")
                    )
                } else {
                    "checking the index".into()
                }
            } else if let Some(total) = progress.total_files.filter(|t| *t > 0)
                && progress.verified_objects > 0
            {
                format!(
                    "checking the index: {} of {total} objects checked",
                    progress.verified_objects
                )
            } else if progress.verified_objects > 0 {
                format!(
                    "checking the index: {} checked",
                    plural(progress.verified_objects, "object", "objects")
                )
            } else {
                "checking the index".into()
            }
        } else if let Some(total) = progress.total_files.filter(|t| *t > 0)
            && progress.verified_objects > 0
        {
            format!(
                "checking the index: {} of {total} files checked",
                progress.verified_objects
            )
        } else if progress.verified_objects > 0 {
            format!(
                "checking the index: {} checked",
                plural(progress.verified_objects, "file", "files")
            )
        } else {
            "checking the index".into()
        };
    }
    if progress.work == Some(JobWork::CleaningUp)
        || (progress.work.is_none() && kind == JobKind::Maintain)
    {
        return if progress.verified_objects > 0 {
            if progress.unit == Some(ProgressUnit::ObjectsReclaimed) {
                format!(
                    "cleaning up: {} reclaimed",
                    plural(progress.verified_objects, "object", "objects")
                )
            } else if progress.unit == Some(ProgressUnit::ObjectsChecked) {
                format!(
                    "cleaning up: {} checked",
                    plural(progress.verified_objects, "object", "objects")
                )
            } else {
                format!(
                    "cleaning up: {} cleaned up",
                    plural(progress.verified_objects, "file", "files")
                )
            }
        } else {
            "cleaning up".into()
        };
    }
    if progress.work == Some(JobWork::Recovering)
        || (progress.work.is_none() && kind == JobKind::Recover)
    {
        return "recovering the index".into();
    }
    if progress.work.is_none() && kind == JobKind::Repair {
        return match progress.phase {
            WorkPhase::Verifying => "checking the index".into(),
            WorkPhase::Retiring => "cleaning up".into(),
            _ => "repairing the index".into(),
        };
    }
    match progress.phase {
        WorkPhase::Starting => "starting".into(),
        WorkPhase::Discovering => match progress.discovered_files.filter(|n| *n > 0) {
            Some(found) => format!(
                "looking for files: {} found",
                plural(found, "file", "files")
            ),
            None => "looking for files".into(),
        },
        WorkPhase::Extracting => {
            let read_count = progress
                .captured_files
                .max(progress.indexed_files.unwrap_or(0));
            if let Some(total) = progress.total_files.filter(|t| *t > 0 && read_count <= *t) {
                format!("reading files: {read_count} of {total} files read")
            } else if read_count > 0 {
                format!(
                    "reading files: {} read",
                    plural(read_count, "file", "files")
                )
            } else {
                "reading files".into()
            }
        }
        WorkPhase::Preparing => {
            if progress.prepared_changes > 0 {
                format!(
                    "preparing the index: {} prepared",
                    plural(progress.prepared_changes, "change", "changes")
                )
            } else {
                "preparing the index".into()
            }
        }
        WorkPhase::Publishing => {
            if progress.committed_changes > 0 && progress.prepared_changes > 0 {
                format!(
                    "saving the index: {} of {} changes saved",
                    progress.committed_changes, progress.prepared_changes
                )
            } else if progress.committed_changes > 0 {
                format!(
                    "saving the index: {} saved",
                    plural(progress.committed_changes, "change", "changes")
                )
            } else {
                "saving the index".into()
            }
        }
        WorkPhase::Embedding => "preparing for search".into(),
        WorkPhase::Verifying => {
            if progress.verified_objects > 0 {
                format!(
                    "checking the index: {} checked",
                    plural(progress.verified_objects, "file", "files")
                )
            } else {
                "checking the index".into()
            }
        }
        WorkPhase::Recovering => "recovering the index".into(),
        WorkPhase::Retiring => {
            if progress.verified_objects > 0 {
                format!(
                    "cleaning up: {} cleaned up",
                    plural(progress.verified_objects, "file", "files")
                )
            } else {
                "cleaning up".into()
            }
        }
        WorkPhase::Finished => "finishing".into(),
    }
}

fn cli_progress_detail(observation: &ProgressObservation, removal_pending: bool) -> String {
    if observation.job.state != JobState::Running {
        return format!(
            "waiting: {}",
            cli_job_activity(
                observation.job.kind,
                observation.progress.work.or(observation.job.work),
                observation.progress.activity,
                removal_pending
            )
        );
    }
    let progress = &observation.progress;
    let mut parts = vec![cli_step_text(
        observation.job.kind,
        progress,
        removal_pending,
    )];
    parts.push(format!(
        "running for {}",
        format_cli_duration(progress.elapsed_ms)
    ));
    if !progress.paused
        && (progress.stalled || progress.unpaused_idle_ms >= NO_PROGRESS_THRESHOLD_MS)
    {
        parts.push(format!(
            "no progress for {}",
            format_cli_duration(progress.unpaused_idle_ms)
        ));
    }
    parts.join("; ")
}

#[cfg(test)]
pub(super) fn refresh(
    native: &dyn Native,
    folders: &[Folder],
    wait: Option<Option<Instant>>,
    pause: &mut dyn FnMut(Duration),
) -> Outcome {
    refresh_with_status(native, folders, wait, None, pause)
}

pub(super) fn refresh_with_status(
    native: &dyn Native,
    folders: &[Folder],
    wait: Option<Option<Instant>>,
    mut make_attempt: Option<&mut dyn FnMut() -> Result<ReadAttemptBudget, CliFailure>>,
    pause: &mut dyn FnMut(Duration),
) -> Outcome {
    let queued = match refresh_jobs(native, folders, wait, pause) {
        Ok(queued) => queued,
        Err(Unfinished { failure, jobs }) => return Err(keep(failure, rows(&jobs)?)),
    };
    let mut json_rows = Vec::with_capacity(queued.len());
    let mut text = String::new();
    for Queued { folder, job, nonce } in &queued {
        let mut fields = json!({"job": value(job)?, "request_nonce": nonce});
        // A refresh that this command waited for and that succeeded is told in
        // words. Every other job keeps its ID: `airk job wait` takes it.
        let finished = wait.is_some() && job.state == JobState::Succeeded;
        if !finished {
            text.push_str(&format!(
                "{}: {} {}\n",
                folder.name,
                job.id,
                job::state(job)
            ));
        }
        if finished && let Some(attempt_fn) = make_attempt.as_deref_mut() {
            match attempt_fn().and_then(|budget| index_status(native, folder, &budget)) {
                Ok(status) => {
                    text.push_str(&refreshed_text(&folder.name, files_after(job, &status)));
                    if let Some(in_use) = status.pointer("/omissions/in_use_files")
                        && let Some(in_use_obj) = in_use.as_object()
                    {
                        fields["in_use_files"] = in_use.clone();
                        append_in_use_files(&mut text, in_use_obj, None);
                    }
                }
                Err(_) => {
                    fields["in_use_check_failed"] = json!(true);
                    text.push_str(&refreshed_text(&folder.name, None));
                    text.push_str(&format!(
                        "  Could not check for files in use. Run airk index status --in {}\n",
                        crate::contract::literal::literal(&folder.name)
                    ));
                }
            }
        } else if finished {
            text.push_str(&refreshed_text(&folder.name, None));
        }
        json_rows.push(folder.row(fields));
    }
    Answer::new(json!({"folders": json_rows}), text)
}

/// The number of files in the index that this job's refresh left. It is given
/// only when the status read after the wait is the service's own answer, not a
/// cached one, and names the publication that the job reported. A later
/// refresh may have replaced that publication: then nothing is attributed.
fn files_after(job: &JobRecord, status: &Value) -> Option<u64> {
    let airk_core::service::JobOutcome::Succeeded {
        revision: Some(revision),
    } = job.outcome.as_ref()?
    else {
        return None;
    };
    let token = status.pointer("/publication/token")?.as_str()?;
    (status["cached"] == false && token == revision.to_string())
        .then_some(status["files"].as_u64())
        .flatten()
}

/// What a finished refresh can say from the facts the service gives: that it
/// finished and how many files the index has now. The service does not report
/// how many files a refresh read again, added or removed, and a refresh that
/// found nothing new keeps the publication it had. So the words never say
/// that something changed or that nothing did. The job ID stays in the JSON.
fn refreshed_text(name: &str, files: Option<u64>) -> String {
    match files {
        Some(1) => format!("{name}: refresh finished. 1 file in the index.\n"),
        Some(files) => format!("{name}: refresh finished. {files} files in the index.\n"),
        None => format!("{name}: refresh finished.\n"),
    }
}

/// One folder's index job and the request that started it.
pub(in crate::cli) struct Queued<'a> {
    pub folder: &'a Folder,
    pub job: JobRecord,
    pub(in crate::cli) nonce: Incarnation,
}

/// A refresh that did not finish, and the jobs that exist nevertheless.
pub(in crate::cli) struct Unfinished<'a> {
    pub failure: CliFailure,
    pub jobs: Vec<Queued<'a>>,
}

/// Queue one keyed index job for each folder. Every request is saved with the
/// service before the first one is submitted, so a refused folder starts no
/// job at all. `wait` is the end of the waiting time, when waiting.
pub(in crate::cli) fn refresh_jobs<'a>(
    native: &dyn Native,
    folders: &'a [Folder],
    wait: Option<Option<Instant>>,
    pause: &mut dyn FnMut(Duration),
) -> Result<Vec<Queued<'a>>, Unfinished<'a>> {
    let mut saved = Vec::new();
    for folder in folders {
        match save(native, folder) {
            Ok(nonce) => saved.push(nonce),
            Err(failure) => {
                for nonce in saved {
                    let _ = native.ask(ControlMethod::ClientRequestForget { nonce });
                }
                let jobs = Vec::new();
                return Err(Unfinished { failure, jobs });
            }
        }
    }
    let mut jobs = Vec::new();
    for (folder, nonce) in folders.iter().zip(saved) {
        match submit(native, folder, nonce) {
            Ok(job) => jobs.push(Queued { folder, job, nonce }),
            Err(failure) => return Err(Unfinished { failure, jobs }),
        }
    }
    if let Some(until) = wait {
        for at in 0..jobs.len() {
            match job::wait(native, jobs[at].job.id, until, pause) {
                Ok(job) => jobs[at].job = job,
                Err(failure) => {
                    // The failure holds the job as it was last seen.
                    let seen = failure.data.as_ref().and_then(|data| data.get("job"));
                    if let Some(Ok(job)) = seen.cloned().map(serde_json::from_value) {
                        jobs[at].job = job;
                    }
                    return Err(Unfinished { failure, jobs });
                }
            }
        }
    }
    Ok(jobs)
}

pub(in crate::cli) fn rows(queued: &[Queued<'_>]) -> Result<Vec<Value>, CliFailure> {
    queued
        .iter()
        .map(|Queued { folder, job, nonce }| {
            Ok(folder.row(json!({"job": value(job)?, "request_nonce": nonce})))
        })
        .collect()
}

/// A key for one job request. The service that issues it must hold the catalog
/// that `folder` was read from: another one may bind the folder differently.
fn job_key(native: &dyn Native, folder: &Folder) -> Result<RequestKey, CliFailure> {
    let key = mint(native)?;
    if key.namespace == folder.namespace {
        return Ok(key);
    }
    Err(refused(
        "scoped_read_unavailable",
        "The folder library was replaced before any work started. Run the command again.",
    ))
}

fn save(native: &dyn Native, folder: &Folder) -> Result<Incarnation, CliFailure> {
    let (key, caller) = (job_key(native, folder)?, crate::journal::mint()?);
    let response = native.ask(ControlMethod::ClientRequestPrepare {
        caller,
        key: key.clone(),
        request: Box::new(ControlMethod::Enqueue {
            project: folder.binding,
            caller,
            key,
            kind: JobKind::Index,
        }),
    })?;
    match response {
        ControlResponse::ClientRequestPrepared { nonce, .. } => Ok(nonce),
        other => Err(refusal(&other)),
    }
}

/// Submit a saved request. Its record is dropped once its job is known.
fn submit(
    native: &dyn Native,
    folder: &Folder,
    nonce: Incarnation,
) -> Result<JobRecord, CliFailure> {
    let check = format!("airk job list --in {}", folder.id);
    match native.change(ControlMethod::ClientRequestSubmit { nonce }, &check)? {
        ControlResponse::Job { job } => {
            // The job exists; a record that stays only takes space.
            let _ = native.ask(ControlMethod::ClientRequestForget { nonce });
            Ok(job)
        }
        other => Err(uncertain(refusal(&other), &check)),
    }
}

/// Preparing a rebuild inspects the index first. It is not the rebuild.
const PLAN_BUDGET: Duration = Duration::from_secs(90);
const PLAN_POLL: Duration = Duration::from_millis(500);

/// The reviewed plan of a rebuild, once the index was inspected. A plan that
/// is not ready in time is canceled, so the message can say so.
fn review(
    native: &dyn Native,
    folder: &Folder,
    pause: &mut dyn FnMut(Duration),
) -> Result<MaintenancePlan, CliFailure> {
    let create = || {
        native.ask(ControlMethod::PlanCreate {
            caller: crate::journal::mint()?,
            key: job_key(native, folder)?,
            request: RepairRequest {
                selection: RepairSelection::Selected(vec![folder.binding]),
                operation: RepairOperation::Rebuild,
            },
        })
    };
    let mut created = create()?;
    // Dropping a finished plan for this one ends the request epoch, and the
    // service then created nothing. A new key belongs to the new epoch.
    if matches!(&created, ControlResponse::Failure { code } if code == "maintenance_key_expired") {
        created = create()?;
    }
    let ControlResponse::Plan { plan } = created else {
        return Err(refusal(&created));
    };
    let id = plan.id;
    follow(
        native,
        plan,
        Some(Instant::now() + PLAN_BUDGET),
        pause,
        |plan| !matches!(plan.phase, PlanPhase::Planning),
    )
    .map_err(|mut failure| {
        cancel(native, id);
        if failure.error.code == "job_wait_timeout" {
            failure.error.message =
                "The index could not be inspected in time. Nothing was rebuilt.".into();
            failure = failure.with_hint(&format!("airk index status --in {}", folder.id));
        }
        failure
    })
}

/// The service keeps four plans and only drops finished ones. A plan that
/// this command will not start must not stay in the way of the next one.
fn cancel(native: &dyn Native, id: Sha256Digest) {
    let _ = native.ask(ControlMethod::PlanCancel { id });
}

/// What a rebuild would do, and the disk space it needs. Starts nothing.
pub(super) fn preview_rebuild(
    native: &dyn Native,
    folder: &Folder,
    pause: &mut dyn FnMut(Duration),
) -> Outcome {
    let plan = review(native, folder, pause)?;
    let (id, ready) = (plan.id, plan.phase == PlanPhase::Ready);
    let page = plan_items(native, id);
    if ready {
        cancel(native, id);
    }
    let page = page?;
    if !ready {
        return ended(folder, &page);
    }
    let mut text = format!(
        "Rebuild of {}. This is a preview: nothing was changed.\n",
        folder.name
    );
    let mut unavailable = false;
    for item in &page.items {
        let seen = item.inspection.as_ref().map(|seen| &seen.snapshot);
        let damaged = item
            .code
            .as_deref()
            .is_some_and(|code| code.starts_with("rebuild_review_"));
        unavailable |= damaged;
        if let Some(files) = seen.and_then(|seen| seen.indexed_files) {
            text.push_str(&format!("  Files in the index now: {files}\n"));
        }
        match seen.and_then(|seen| seen.storage.as_ref()) {
            Some(storage) => text.push_str(&format!(
                "  Disk space for the new index: about {}\n  Free for it: {}\n",
                size(storage.replacement_estimate_bytes),
                size(storage.physical_available_growth_bytes)
            )),
            None => text.push_str("  Disk space for the new index: not known\n"),
        }
        if let Some(code) = &item.code
            && !damaged
        {
            let reason = airk_core::service::rebuild_failure_message(code)
                .unwrap_or_else(|| format!("Not possible now: {code}"));
            text.push_str(&format!("  {reason}\n"));
        }
    }
    let availability = if unavailable {
        "Searches of this folder are unavailable until the rebuild finishes."
    } else {
        "The old index answers until the new one is ready."
    };
    text.push_str(&format!(
        "{availability}\nStart it with: airk index rebuild --in {}\n",
        folder.id
    ));
    Answer::new(document(&page)?, text)
}

/// A number of bytes, rounded to one decimal of its largest binary unit.
fn size(bytes: u64) -> String {
    let (mut tenths, mut unit) = (u128::from(bytes) * 10, "bytes");
    for larger in ["KiB", "MiB", "GiB", "TiB"] {
        if tenths < 10_240 {
            break;
        }
        (tenths, unit) = ((tenths + 512) / 1024, larger);
    }
    match unit {
        "bytes" => format!("{bytes} bytes"),
        unit => format!("{}.{} {unit}", tenths / 10, tenths % 10),
    }
}

pub(super) fn rebuild(
    native: &dyn Native,
    folder: &Folder,
    wait: Option<Option<Instant>>,
    pause: &mut dyn FnMut(Duration),
) -> Outcome {
    let ready = review(native, folder, pause)?;
    let (PlanPhase::Ready, Some(preview)) = (ready.phase, ready.preview_digest) else {
        return finished(native, folder, ready);
    };
    let started = native.change(
        ControlMethod::PlanExecute {
            id: ready.id,
            preview,
            allow_fallback: false,
        },
        &format!("airk job list --in {}", folder.id),
    )?;
    let ControlResponse::Plan { plan } = started else {
        cancel(native, ready.id);
        return Err(refusal(&started));
    };
    let plan = match wait {
        Some(until) => follow(native, plan, until, pause, |plan| {
            matches!(plan.phase, PlanPhase::Finished)
        })?,
        None => plan,
    };
    finished(native, folder, plan)
}

/// Ask for the plan until `done`, or fail at `until`.
fn follow(
    native: &dyn Native,
    mut plan: MaintenancePlan,
    until: Option<Instant>,
    pause: &mut dyn FnMut(Duration),
    done: impl Fn(&MaintenancePlan) -> bool,
) -> Result<MaintenancePlan, CliFailure> {
    while !done(&plan) {
        if until.is_some_and(|until| Instant::now() + PLAN_POLL > until) {
            let mut failure = refused(
                "job_wait_timeout",
                "The rebuild is still running. It goes on without this command.",
            )
            .with_data(NativeData::document(json!({"plan": value(&plan)?}))?);
            failure.error.retryable = true;
            return Err(failure.with_hint("airk job list"));
        }
        pause(PLAN_POLL);
        match native.ask(ControlMethod::Plan { id: plan.id })? {
            ControlResponse::Plan { plan: next } => plan = next,
            ControlResponse::Retry(ManagementRetry { retry_after_ms, .. }) => {
                pause(Duration::from_millis(retry_after_ms.get()));
            }
            other => return Err(refusal(&other)),
        }
    }
    Ok(plan)
}

fn plan_items(native: &dyn Native, id: Sha256Digest) -> Result<PlanPage, CliFailure> {
    match native.ask(ControlMethod::PlanItems {
        id,
        after: None,
        // One folder has one item. The service refuses a page of more than 32.
        limit: 1,
    })? {
        ControlResponse::PlanItems { page } => Ok(page),
        other => Err(refusal(&other)),
    }
}

fn document(page: &PlanPage) -> Result<Value, CliFailure> {
    Ok(json!({"plan": value(&page.plan)?, "items": value(&page.items)?}))
}

fn finished(native: &dyn Native, folder: &Folder, plan: MaintenancePlan) -> Outcome {
    ended(folder, &plan_items(native, plan.id)?)
}

/// The plan with its items. A plan that ended without success is a failure.
fn ended(folder: &Folder, page: &PlanPage) -> Outcome {
    let document = document(page)?;
    let rebuilt_with_cleanup = page.plan.phase == PlanPhase::Finished
        && page.plan.outcome == Some(PlanOutcome::PartialFailure)
        && matches!(page.items.as_slice(), [item]
            if item.phase == airk_core::service_maintenance::ItemPhase::Succeeded
                && item.result_revision.is_some() && item.cleanup_pending);
    if page.plan.phase == PlanPhase::Finished
        && page.plan.outcome != Some(PlanOutcome::Succeeded)
        && !rebuilt_with_cleanup
    {
        let reason = page
            .items
            .iter()
            .find_map(|item: &PlanItem| item.code.as_deref());
        let (code, message) = if page.plan.outcome == Some(PlanOutcome::Canceled) {
            ("job_canceled", "The rebuild was canceled.".to_owned())
        } else {
            let detail = reason.and_then(airk_core::service::rebuild_failure_message);
            (
                "job_failed",
                detail.unwrap_or_else(|| {
                    let reason = reason.map_or_else(String::new, |code| format!(": {code}"));
                    format!("The rebuild failed{reason}.")
                }),
            )
        };
        return Err(refused(code, &message).with_data(NativeData::document(document)?));
    }
    let text = if rebuilt_with_cleanup {
        format!("Rebuilt {}. Cleanup is still pending.", folder.name)
    } else if page.plan.phase == PlanPhase::Finished {
        format!("Rebuilt {}.", folder.name)
    } else {
        format!(
            "Rebuilding {}. Check it with: airk index status --in {}",
            folder.name, folder.id
        )
    };
    Answer::new(document, text)
}

/// Pause or resume indexing of every folder in scope.
pub(super) fn set_paused(native: &dyn Native, base: &ReadBase, paused: bool) -> Outcome {
    let folders = Catalog::read(native)?.whole_folders(native, base)?;
    let (mut rows, mut text) = (Vec::new(), String::new());
    for folder in &folders {
        let changed = native
            .change(
                ControlMethod::Pause {
                    project: folder.binding,
                    paused,
                },
                &format!("airk index status --in {}", folder.id),
            )
            .and_then(|response| match response {
                ControlResponse::Registered { .. } => value(&response),
                other => Err(refusal(&other)),
            });
        match changed {
            Ok(reply) => rows.push(folder.row(json!({"reply": reply}))),
            Err(failure) => return Err(keep(failure, rows)),
        }
        text.push_str(&format!(
            "{}: indexing {}\n",
            folder.name,
            if paused { "paused" } else { "resumed" }
        ));
    }
    Answer::new(json!({"folders": rows}), text)
}

/// Turn watching on or off. `airk folder edit --watch` uses it too.
pub(super) fn set_watch(native: &dyn Native, folder: &Folder, enabled: bool) -> Outcome {
    let response = native.change(
        ControlMethod::ConfigureWatch {
            project: folder.binding,
            enabled,
        },
        &format!("airk index status --in {}", folder.id),
    )?;
    if !matches!(response, ControlResponse::Watch { .. }) {
        return Err(refusal(&response));
    }
    Answer::new(
        folder.row(json!({"reply": value(&response)?})),
        format!(
            "{}: watching {}",
            folder.name,
            if enabled { "on" } else { "off" }
        ),
    )
}

fn purge(cx: &mut Context, selection: &Selection, command: &PurgeIndex) -> Outcome {
    let step = command.review.step(super::can_ask(cx, command.output))?;
    let native = connect(selection)?;
    let mut terminal = Terminal {
        input: cx.io.stdin,
        output: cx.io.stdout,
    };
    purge_index(&native, step, &mut terminal, &command.folder)
}

/// Review and delete what a removed folder left on disk.
fn purge_index(native: &dyn Native, step: Step, terminal: &mut Terminal, folder: &str) -> Outcome {
    let previewed = step == Step::Preview;
    let change = Change {
        command: "index purge",
        typed: json!({"folder": folder}),
    };
    let mut answer = review::catalog(native, &change, step, terminal, |library, _| {
        let index = library.removed(folder)?;
        Ok(Edit::Operation(CatalogOperation::PurgeIndex {
            id: index.id,
            expected_definition_revision: index.definition_revision,
        }))
    })?;
    if !previewed {
        answer
            .text
            .push_str("\nAIRK deletes the index and this folder's usage counts in the background.");
    }
    Ok(answer)
}

/// What a folder that was just removed still takes on disk, and the command
/// that deletes it. Nothing when its index is already gone.
pub(super) fn kept(native: &dyn Native, folder: &str) -> String {
    let stored = || -> Result<Option<String>, CliFailure> {
        let library = Catalog::read(native)?;
        let index = library.removed(folder)?;
        if index.index_data != Some(RemovedIndexData::Retained) {
            return Ok(None);
        }
        let response = native.ask(ControlMethod::CatalogPreview {
            request: CatalogRequest {
                caller: crate::journal::mint()?,
                key: mint(native)?,
                expected_catalog_revision: library.revision,
                operation: CatalogOperation::PurgeIndex {
                    id: index.id,
                    expected_definition_revision: index.definition_revision,
                },
            },
        })?;
        let ControlResponse::CatalogPreview { preview, .. } = &response else {
            return Err(refusal(&response));
        };
        let mut text = String::from("\nIts index is still stored in");
        for kept in &preview.retained_index {
            text.push_str(&format!("\n  {}", review::stored_text(kept)));
        }
        Ok(Some(format!(
            "{text}\nTo delete it: airk index purge --in {}",
            index.id
        )))
    };
    match stored() {
        Ok(text) => text.unwrap_or_default(),
        Err(_) => "\nIts index is still stored. To delete it, use airk index purge.".into(),
    }
}

#[cfg(test)]
mod tests;

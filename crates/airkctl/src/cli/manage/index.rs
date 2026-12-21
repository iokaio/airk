// SPDX-License-Identifier: Apache-2.0
//! `airk index`: the state and the upkeep of indexes. Each command names its
//! folders with `--in`, and a group must hold whole folders only.
use super::{
    super::{Context, Selection, reads},
    Answer, Catalog, Folder, InScope, JsonOutput, Native, Outcome, Scope, connect, finish,
    internal, job, refusal, refused,
    review::{self, Change, Edit, ReviewOptions, Step, Terminal, mint},
    uncertain, value,
};
use crate::contract::{
    markdown::folder_freshness_text,
    reads::ReadBase,
    reply::{CliFailure, NativeData},
};
use airk_core::{
    catalog_management::{CatalogOperation, CatalogRequest},
    identity::{Incarnation, Sha256Digest},
    index_catalog::RemovedIndexData,
    index_freshness::{FolderFreshness, FreshnessReason},
    read_attempt::ReadAttemptBudget,
    service::{
        ControlMethod, ControlResponse, JobKind, JobRecord, JobState, ManagementRetry, RequestKey,
        ToolResponseMode, ToolSelection,
    },
    service_maintenance::{
        MaintenancePlan, PlanItem, PlanOutcome, PlanPage, PlanPhase, RepairOperation,
        RepairRequest, RepairSelection,
    },
    service_resources::{WORKER_START_EXHAUSTED, WORKER_START_EXHAUSTED_MESSAGE},
    usage::ClientFamily,
};
use airk_ipc::agent_clients::check::IndexCause;
use clap::Subcommand;
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum IndexCommand {
    /// Show what is indexed, how current it is, and what runs now.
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
                let folders = Catalog::read(&native)?.whole_folders(&native, &base)?;
                status(&native, &folders, &attempt)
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
                refresh(&native, &folders, wait.wait.then_some(until), &mut pause)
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

/// The service's index status is served only through its tool dispatcher.
pub(super) const STATUS_TOOL: &str = "airk_status";

/// The unchanged `airk.index.status/3` document of one folder.
fn index_status(
    native: &dyn Native,
    folder: &Folder,
    attempt: &ReadAttemptBudget,
) -> Result<Value, CliFailure> {
    let response = native.ask(ControlMethod::ToolsCall {
        tool: STATUS_TOOL.into(),
        arguments: Map::new(),
        // The owner's own read. An open read is an agent's, and is refused for
        // a folder without MCP access.
        selection: ToolSelection::Project {
            binding: folder.binding,
        },
        response_mode: ToolResponseMode::Full,
        usage_client: ClientFamily::Cli,
        read_attempt: Some(*attempt),
    })?;
    let result = match response {
        ControlResponse::ToolResult { result } => result,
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
            failure.error.message = format!("The index of {} is busy. Try again.", folder.name);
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
    let mut message = format!("The index status of {} is not available.", folder.name);
    if code == WORKER_START_EXHAUSTED {
        message.push(' ');
        message.push_str(WORKER_START_EXHAUSTED_MESSAGE);
    }
    refused(code, &message)
}

/// Index, progress and watch state of each folder. When one folder cannot be
/// read, the failure keeps the rows that could.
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
    let freshness = serde_json::from_value::<FolderFreshness>(status["freshness"].clone())
        .map_or_else(
            |_| word("/freshness/state"),
            |folder| folder_freshness_text(&folder),
        );
    let mut line = format!(
        "{}\n  Files: {}\n  Freshness: {}\n  Index: {}\n  Watching: {}\n",
        folder.name,
        status["files"]
            .as_u64()
            .map_or_else(|| "unknown".into(), |files| files.to_string()),
        freshness,
        word("/discovery_readiness/state"),
        if watch.enabled { "on" } else { "off" },
    );
    if *project_paused == Some(true) {
        line.push_str("  Indexing: paused\n");
    } else if let Some(observation) = observation {
        line.push_str(&format!(
            "  Job: {} {}\n",
            observation.job.id,
            job::state(&observation.job)
        ));
    }
    if !queued_jobs.is_empty() {
        line.push_str(&format!("  Waiting jobs: {}\n", queued_jobs.len()));
    }
    let row = folder.row(json!({
        "index_status": status, "progress": value(&progress)?, "watch": value(watch)?,
    }));
    Ok((row, line))
}

pub(super) fn refresh(
    native: &dyn Native,
    folders: &[Folder],
    wait: Option<Option<Instant>>,
    pause: &mut dyn FnMut(Duration),
) -> Outcome {
    let queued = match refresh_jobs(native, folders, wait, pause) {
        Ok(queued) => queued,
        Err(Unfinished { failure, jobs }) => return Err(keep(failure, rows(&jobs)?)),
    };
    let text = queued
        .iter()
        .map(|Queued { folder, job, .. }| {
            format!("{}: {} {}\n", folder.name, job.id, job::state(job))
        })
        .collect::<String>();
    Answer::new(json!({"folders": rows(&queued)?}), text)
}

/// One folder's index job and the request that started it.
pub(in crate::cli) struct Queued<'a> {
    pub folder: &'a Folder,
    pub job: JobRecord,
    nonce: Incarnation,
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
    for item in &page.items {
        let seen = item.inspection.as_ref().map(|seen| &seen.snapshot);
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
        if let Some(code) = &item.code {
            text.push_str(&format!("  Not possible now: {code}\n"));
        }
    }
    text.push_str(&format!(
        "The old index answers until the new one is ready.\nStart it with: airk index rebuild --in {}\n",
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
    if page.plan.phase == PlanPhase::Finished && page.plan.outcome != Some(PlanOutcome::Succeeded) {
        let reason = page
            .items
            .iter()
            .find_map(|item: &PlanItem| item.code.as_deref())
            .map_or_else(String::new, |code| format!(": {code}"));
        let (code, message) = if page.plan.outcome == Some(PlanOutcome::Canceled) {
            ("job_canceled", "The rebuild was canceled".to_owned())
        } else {
            ("job_failed", format!("The rebuild failed{reason}"))
        };
        return Err(
            refused(code, &format!("{message}.")).with_data(NativeData::document(document)?)
        );
    }
    let text = if page.plan.phase == PlanPhase::Finished {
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

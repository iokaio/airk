// SPDX-License-Identifier: Apache-2.0
//! Workbench command projections over the existing CLI and native owners.
use super::{
    Context, Output, ReadProjection, Selection, call, fail, json_line, open_call, operation_failed,
    print_json, usage,
};
use crate::{
    contract::{ErrorLine, ExitClass},
    workbench::{
        Command as WorkbenchCommand, ConsoleOptions, GeneralCommand, IndexCommand, ReadInput,
        ReadScope, RecordListInput, RecordReadInput, RecordsCommand,
    },
};
use airk_core::{
    service::{ControlMethod, ControlResponse, ToolSelection},
    workbench_records::reads::{
        ProjectWorkListOutcome, ProjectWorkListResult, READ_WORK_TOOL, ReadRefusal, ReadWork,
        ReadWorkOutcome, ReadWorkResponse, WorkListOutcome, WorkReadClass, WorkReadRef, WorkView,
    },
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{borrow::Cow, io::Read, path::Path};

mod chat;
mod export;
pub(super) mod record_text;
pub(super) mod settings;
#[cfg(test)]
mod tests;

pub(super) fn enter(
    cx: &mut Context,
    selection: Selection,
    mut launch: ConsoleOptions,
    action: Option<WorkbenchCommand>,
) -> u8 {
    launch.project = selection.catalog_project;
    if let Some(action) = action {
        if launch.console
            || launch.web
            || launch.project.is_some()
            || !launch.index.is_empty()
            || launch.adapter.is_some()
            || launch.edit_mode.is_some()
        {
            return usage(
                cx,
                "Workbench launch options cannot be combined with a subcommand.",
            );
        }
        return run(cx, action);
    }
    if launch.web {
        return open(cx, selection, launch.project);
    }
    if launch.project.is_none() && !launch.index.is_empty() {
        return usage(cx, "--index requires --project for the Workbench console.");
    }
    chat::console(cx, selection, launch)
}

fn run(cx: &mut Context, action: WorkbenchCommand) -> u8 {
    match action {
        WorkbenchCommand::OwnerStdio => crate::workbench::open(),
        WorkbenchCommand::Clients => crate::workbench::clients(cx.io.stdout),
        WorkbenchCommand::Agent { action } => {
            crate::workbench::agent(action, cx.io.stdin, cx.io.stdout)
        }
        WorkbenchCommand::ChildMcp => crate::workbench::child_mcp(cx.io.stdin, cx.io.stdout),
        WorkbenchCommand::EvidenceMcp => crate::workbench::evidence_mcp(cx.io.stdin, cx.io.stdout),
        WorkbenchCommand::Preview {
            binding,
            prompt_file,
            draft,
        } => chat::preview(cx, binding, prompt_file, draft),
        WorkbenchCommand::Send { preview_file } => {
            drop(preview_file);
            chat::owner_unavailable(cx)
        }
    }
}

pub(super) fn general(cx: &mut Context, selection: Selection, action: GeneralCommand) -> u8 {
    match action {
        GeneralCommand::Project { id } => {
            let Some(id) = id.or(selection.catalog_project) else {
                return usage(cx, "Name a catalog project with --project or its ID.");
            };
            if selection
                .catalog_project
                .is_some_and(|project| project != id)
            {
                return fail(cx, &super::scope_selection::catalog_scope_error());
            }
            let root = match super::window_control(cx, &selection) {
                Ok(root) => root,
                Err(code) => return code,
            };
            match crate::admin::describe_project(&root, super::VERSION, id) {
                Ok(description) => match cx.output {
                    Output::Text => print_json(cx, &description),
                    Output::Json => json_line(cx, &description),
                },
                Err(error) => fail(cx, &error),
            }
        }
        GeneralCommand::Citation { action } => citation(cx, selection, action),
        GeneralCommand::Result {
            action: crate::workbench::ResultCommand::Export { source },
        } => export::run(cx, source),
        GeneralCommand::Trail { input } => native_read(
            cx,
            selection,
            airk_core::workbench_records::reads::TRAIL_QUERY_TOOL,
            input,
            "",
            None,
        ),
        GeneralCommand::Help { topic, input } => {
            native_read(cx, selection, "airk_help", input, "topic", topic)
        }
    }
}

pub(super) fn records(cx: &mut Context, selection: Selection, action: RecordsCommand) -> u8 {
    match action {
        RecordsCommand::Read { input } => {
            native_read(cx, selection, READ_WORK_TOOL, input, "", None)
        }
        RecordsCommand::List(input) => list_records(cx, selection, input),
        RecordsCommand::Show { class, input } => {
            read_record(cx, selection, input, class.into(), WorkView::Detail, None)
        }
        RecordsCommand::Trace {
            class,
            input,
            cursor,
        } => read_record(cx, selection, input, class.into(), WorkView::Trace, cursor),
        RecordsCommand::Settings { action } => settings::records(cx, selection, action),
        RecordsCommand::Owner => record_owner(cx, &selection),
    }
}

pub(super) fn index(cx: &mut Context, selection: Selection, action: IndexCommand) -> u8 {
    match action {
        IndexCommand::Status { input, reply } => {
            let mut arguments = match crate::tools::read_arguments(
                input.args.as_deref(),
                input.args_file.as_deref(),
            ) {
                Ok(arguments) => arguments,
                Err(error) => return usage(cx, &format!("{error:#}")),
            };
            if let Some(detail) = reply.reply_detail {
                if input.args.is_some() || input.args_file.is_some() {
                    return usage(
                        cx,
                        "--reply-detail cannot be combined with --args or --args-file.",
                    );
                }
                arguments.insert("reply_detail".into(), detail.into());
            }
            index_status(cx, selection, arguments, input.scope)
        }
        IndexCommand::Pause { scope } => {
            index_control(cx, selection, scope, |project| ControlMethod::Pause {
                project,
                paused: true,
            })
        }
        IndexCommand::Resume { scope } => {
            index_control(cx, selection, scope, |project| ControlMethod::Pause {
                project,
                paused: false,
            })
        }
        IndexCommand::Watch { mode, scope } => index_control(cx, selection, scope, |project| {
            if mode == "status" {
                ControlMethod::Watch { project }
            } else {
                ControlMethod::ConfigureWatch {
                    project,
                    enabled: mode == "on",
                }
            }
        }),
    }
}

fn index_status(
    cx: &mut Context,
    selection: Selection,
    arguments: Map<String, Value>,
    scope: ReadScope,
) -> u8 {
    if cx.output != Output::Text
        || !arguments.is_empty()
        || cx.io.window.is_some()
        || !scope.sets.is_empty()
        || scope.workspace.is_some()
        || selection.explicit_registration()
    {
        return scoped_read(cx, selection, "airk_status", arguments, scope);
    }
    let catalog = if scope.indexes.is_empty() && selection.catalog_project.is_none() {
        match super::scope_selection::implicit_catalog(cx, &selection) {
            Ok(Some(super::scope_selection::ImplicitScope::Window(catalog))) => Some(catalog),
            Ok(_) => None,
            Err(code) => return code,
        }
    } else {
        super::scope_selection::catalog(cx, &selection, &scope).ok()
    };
    let Some(catalog) = catalog else {
        return scoped_read(cx, selection, "airk_status", arguments, scope);
    };
    let (headings, progress_unavailable) = vector_status_progress(&catalog);
    if !headings.is_empty() && !progress_unavailable {
        let output = writeln!(
            cx.io.stdout,
            "{}\nRepeat this command with --output json for the full index status.",
            headings.join("\n\n")
        );
        return super::written(cx, output);
    }

    let mut status_body = Vec::new();
    let mut io = super::Io {
        read_attempt: cx.io.read_attempt.clone(),
        stdin: cx.io.stdin,
        stdout: &mut status_body,
        stderr: cx.io.stderr,
        full_responses: cx.io.full_responses,
        window: None,
    };
    let code = scoped_read(
        &mut Context {
            output: Output::Text,
            io: &mut io,
        },
        selection,
        "airk_status",
        arguments,
        scope,
    );
    if progress_unavailable && code == ExitClass::Success.code() {
        let notice = writeln!(
            cx.io.stderr,
            "Could not verify the current vector build for every selected index."
        );
        if notice.is_err() {
            return super::written(cx, notice);
        }
    }

    let summary = settled_vector_summary(&status_body, progress_unavailable);
    let output = match summary {
        Some(summary) => writeln!(
            cx.io.stdout,
            "{summary} Repeat this command with --output json for the full index status."
        ),
        None => cx.io.stdout.write_all(&status_body),
    };
    if output.is_ok() {
        code
    } else {
        super::written(cx, output)
    }
}

fn settled_vector_summary(status: &[u8], progress_unavailable: bool) -> Option<String> {
    if progress_unavailable {
        return None;
    }
    let body: Value = serde_json::from_slice(status).ok()?;
    if body["schema"] == airk_core::combined_reads::COMBINED_READ_SCHEMA {
        let incomplete = "Vector status is incomplete for the selected indexes.";
        let Ok(body) = airk_core::combined_reads::materialize_combined_read(&body) else {
            return Some(incomplete.into());
        };
        let Some(members) = body["members"].as_array() else {
            return Some(incomplete.into());
        };
        if body["partial"] != false
            || body["truncated"] != false
            || !body["error"].is_null()
            || members
                .iter()
                .any(|member| member["outcome"] != "complete" || member["is_error"] != false)
        {
            return Some(incomplete.into());
        }
        let ready = members
            .iter()
            .filter(|member| member["result"]["semantic_readiness"]["state"] == "ready")
            .count();
        return Some(if ready == members.len() {
            format!("All {ready} selected vector indexes are ready.")
        } else {
            format!(
                "{ready} of {} selected vector indexes are ready.",
                members.len()
            )
        });
    }
    (body["semantic_readiness"]["state"] == "ready").then(|| "The vector index is ready.".into())
}

fn vector_status_progress(catalog: &super::scope_selection::CatalogScope) -> (Vec<String>, bool) {
    let mut headings = Vec::new();
    for index in &catalog.indexes {
        let progress = crate::service::request_fenced(
            &catalog.control,
            ControlMethod::Progress {
                project: index.backing.binding,
                include_vector_counts: true,
            },
            super::VERSION,
            Some(catalog.instance),
        );
        let Ok(response @ ControlResponse::Progress { .. }) = progress else {
            return (Vec::new(), true);
        };
        if let Some(heading) = vector_status_heading(&response) {
            if catalog.indexes.len() > 1 {
                headings.push(format!(
                    "{}\n{heading}",
                    record_text::safe(&index.name, false)
                ));
            } else {
                headings.push(heading);
            }
        }
    }
    (headings, false)
}

fn vector_status_heading(response: &airk_core::service::ControlResponse) -> Option<String> {
    use airk_core::service::{JobKind, JobState};
    let airk_core::service::ControlResponse::Progress {
        observation,
        pending_job,
        vector_counts,
        ..
    } = response
    else {
        return None;
    };
    if let Some(observation) = observation
        .as_ref()
        .filter(|row| row.job.kind == JobKind::Vectors && row.job.state == JobState::Running)
    {
        if let Some(counts) = vector_counts.as_ref().filter(|counts| {
            counts.vector_selected_files > 0
                && counts.vector_completed_files <= counts.vector_selected_files
        }) {
            return Some(format!(
                "Vectors: {} of {} files",
                counts.vector_completed_files, counts.vector_selected_files
            ));
        }
        let start = observation
            .observed_unix_ms
            .checked_sub(observation.progress.elapsed_ms);
        let last = observation
            .progress
            .last_advance_age_ms
            .and_then(|age| observation.observed_unix_ms.checked_sub(age));
        return Some(format!(
            "Building vectors · started {} · last activity {}",
            vector_status_time(start),
            vector_status_time(last)
        ));
    }
    pending_job
        .as_ref()
        .filter(|job| job.kind == JobKind::Vectors && job.state == JobState::Running)
        .map(|_| {
            "Building vectors · started not yet reported · last activity not yet reported".into()
        })
}

fn vector_status_time(unix_ms: Option<u64>) -> String {
    unix_ms
        .and_then(|millis| i64::try_from(millis / 1000).ok())
        .and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok())
        .map_or_else(
            || "not yet reported".into(),
            |stamp| {
                format!(
                    "{:02}:{:02}:{:02} UTC",
                    stamp.hour(),
                    stamp.minute(),
                    stamp.second()
                )
            },
        )
}

fn index_control(
    cx: &mut Context,
    selection: Selection,
    scope: ReadScope,
    method: impl FnOnce(airk_core::service::ProjectBinding) -> ControlMethod,
) -> u8 {
    if cx.io.window.is_some() {
        return fail(cx, &super::scope_selection::catalog_scope_error());
    }
    if selection.project.is_some()
        && selection.catalog_project.is_none()
        && scope.indexes.is_empty()
        && scope.sets.is_empty()
        && scope.workspace.is_none()
    {
        return super::project_control(cx, selection, method);
    }
    let resolved = match super::scope_selection::catalog(cx, &selection, &scope) {
        Ok(resolved) => resolved,
        Err(error) => return fail(cx, &error),
    };
    let [index] = resolved.indexes.as_slice() else {
        return fail(cx, &single_index_required());
    };
    super::index_control_request(
        cx,
        &resolved.control,
        method(index.backing.binding),
        Some(resolved.instance),
    )
}

pub(super) fn record_read_requires_single_index(
    tool: &str,
    arguments: &Map<String, Value>,
) -> bool {
    airk_core::tool_names::operation(tool) == READ_WORK_TOOL
        && arguments.get("view").and_then(Value::as_str) != Some("project_list")
}

pub(super) fn single_index_required() -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "workbench_single_index_required",
        false,
        "This operation requires one admitted index. Select it with --index.",
    )
}

pub(super) fn scoring(
    cx: &mut Context,
    selection: &Selection,
    action: crate::workbench::ScoringCommand,
) -> u8 {
    use crate::workbench::ScoringCommand;
    use airk_core::{
        service::ControlMethod,
        workbench_scoring::{Request, ScoringUse},
    };
    let control = match super::control(cx, selection) {
        Ok(control) => control,
        Err(code) => return code,
    };
    let request = |method| crate::service::request(&control, method, super::VERSION);
    let result = (|| {
        let read = || {
            scoring_status(request(ControlMethod::WorkbenchScoring {
                request: Request::Status,
            })?)
        };
        let mut status = read()?;
        if let ScoringCommand::On { screen_context } | ScoringCommand::Off { screen_context } =
            action
        {
            let purpose = if screen_context {
                ScoringUse::ScreenContext
            } else {
                ScoringUse::Search
            };
            let change = scoring_setting(
                &status,
                purpose,
                matches!(action, ScoringCommand::On { .. }),
            );
            match request(change)? {
                ControlResponse::AgentSettings { .. } => status = read()?,
                response => return Err(crate::service::refusal(&response)),
            }
        }
        if cx.output != Output::Json {
            scoring_console_status(cx, &status)?;
        }
        Ok(status)
    })();
    match result {
        Ok(status) => json_line(cx, &status),
        Err(error) => fail(cx, &error),
    }
}

fn scoring_status(
    response: ControlResponse,
) -> Result<airk_core::workbench_scoring::Status, crate::contract::ErrorLine> {
    match response {
        ControlResponse::WorkbenchScoring { scoring } => Ok(scoring),
        response => Err(crate::service::refusal(&response)),
    }
}

fn scoring_setting(
    status: &airk_core::workbench_scoring::Status,
    purpose: airk_core::workbench_scoring::ScoringUse,
    enabled: bool,
) -> airk_core::service::ControlMethod {
    use airk_core::{
        agent_assist::settings::{SettingChange, SettingsApply},
        service::ControlMethod,
    };

    ControlMethod::AgentSettingsApplyOwner {
        request: SettingsApply {
            expected_revision: status.configuration_revision.clone(),
            section: String::new(),
            changes: vec![SettingChange {
                key: purpose.key().into(),
                value: Some(Value::Bool(enabled)),
            }],
            restore_all: false,
            remove_section: false,
        },
    }
}

fn scoring_console_status(
    cx: &mut Context,
    status: &airk_core::workbench_scoring::Status,
) -> Result<(), crate::contract::ErrorLine> {
    writeln!(cx.io.stderr, "{}", scoring_status_text(status))
        .map_err(|error| crate::registration::failed(&error.to_string()))
}

fn scoring_status_text(status: &airk_core::workbench_scoring::Status) -> String {
    use airk_core::workbench_scoring::Verification;
    let verification = match status.verification {
        Verification::Unchecked => "Pending file verification",
        Verification::Verified => "Verified: matches this build's fingerprints",
        Verification::Missing => "Built-in files missing",
        Verification::IntegrityFailed => "Failed: files differ from this build",
    };
    let availability = if status.availability.is_some() {
        "Ready"
    } else {
        "Idle"
    };
    let setting = |enabled| if enabled { "on" } else { "off" };
    format!(
        "Built-in model: {}\nRevision: {}\nVerification: {verification}\nCPU scorer: {availability}\nSearch reranking {} (default on)\nScreen context selection {} (default on)\nReranking results may vary with the query, indexed content, and scoring model.",
        status.model,
        status.model_revision,
        setting(status.search_enabled),
        setting(status.screen_context_enabled)
    )
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn open(
    cx: &mut Context,
    selection: Selection,
    project: Option<airk_core::index_catalog::QueryProjectId>,
) -> u8 {
    let control = match selection.control {
        Some(control) => control,
        None => match super::installed(cx) {
            Ok(verified) => std::path::PathBuf::from(&verified.record.locations.state),
            Err(code) => return code,
        },
    };
    let catalog = web_projects(&control).ok();
    let name = |id| {
        catalog
            .as_ref()
            .and_then(|(items, _)| items.iter().find(|item| item.id == id))
            .map_or_else(
                || id.to_string(),
                |item| record_text::safe(&item.name, false).into_owned(),
            )
    };
    let result =
        crate::workbench::open_browser(&control, project, super::VERSION, name, cx.io.stderr);
    match result {
        Ok(()) => 0,
        Err(error)
            if matches!(
                error.to_string().as_str(),
                "workbench_project_required" | "workbench_project_unavailable"
            ) =>
        {
            let code = error.to_string();
            let catalog = match catalog.as_ref() {
                Some(catalog) => catalog,
                None => {
                    return unavailable(
                        cx,
                        &code,
                        "Could not read the project catalog. Run airk service status, then try again.",
                    );
                }
            };
            match (project, catalog.0.as_slice(), catalog.1) {
                (None, [only], false) => match crate::workbench::open_browser(
                    &control,
                    Some(only.id),
                    super::VERSION,
                    name,
                    cx.io.stderr,
                ) {
                    Ok(()) => 0,
                    Err(error) => report_web_error(cx, error),
                },
                (_, [], false) => unavailable(
                    cx,
                    &code,
                    "No projects are available. Add a folder with airk open --page index-library.",
                ),
                (requested, projects, more) => {
                    let mut message = if requested.is_some() {
                        "The requested project was not found. Choose a project with --project <id>:"
                            .to_owned()
                    } else {
                        "Choose a project with --project <id>:".to_owned()
                    };
                    use std::fmt::Write;
                    for project in projects {
                        let _ = write!(
                            message,
                            "\n  {}  {}",
                            record_text::safe(&project.name, false),
                            project.id
                        );
                    }
                    if more {
                        message.push_str("\nMore projects are available. Run airk workbench to browse the project picker.");
                    }
                    unavailable(cx, &code, &message)
                }
            }
        }
        Err(error) => report_web_error(cx, error),
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn web_projects(
    control: &std::path::Path,
) -> Result<(Vec<airk_core::index_catalog::QueryProject>, bool), ErrorLine> {
    use airk_core::catalog_management::{
        CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES,
    };
    let response = crate::service::request(
        control,
        airk_core::service::ControlMethod::CatalogPage {
            request: CatalogPageRequest {
                kind: CatalogKind::Projects,
                index_id: None,
                project_id: None,
                after: None,
                expected_catalog_revision: None,
                limit: 8,
                max_bytes: MAX_PAGE_BYTES,
            },
        },
        super::VERSION,
    )?;
    match response {
        airk_core::service::ControlResponse::CatalogPage { page, .. } => Ok((
            page.items
                .into_iter()
                .filter_map(|item| match item {
                    CatalogItem::Project(project) => Some(project),
                    _ => None,
                })
                .collect(),
            page.continuation.is_some(),
        )),
        other => Err(crate::service::refusal(&other)),
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn report_web_error(cx: &mut Context, error: anyhow::Error) -> u8 {
    #[cfg(target_os = "linux")]
    if error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>() {
        return unavailable(
            cx,
            "recording_peer_proof_unavailable",
            crate::workbench::owner_refusal_message("recording_peer_proof_unavailable"),
        );
    }
    let code = web_error_code(&error);
    let message = match code.as_str() {
        "service_unavailable" | "service_channel_disconnected" => {
            "Start the AIRK service with airk service start, then try airk workbench --web again."
        }
        "admin_listener_unavailable" => {
            "The AIRK loopback listener is unavailable. Run airk service status to check the service."
        }
        "workbench_helper_health_unavailable" | "workbench_helper_peer_unverified" => {
            "Could not verify the AIRK service identity. Run airk service status, then try again."
        }
        "workbench_helper_listener_changed" | "service_instance_changed" => {
            "The Workbench listener changed during setup. Try airk workbench --web again."
        }
        "workbench_helper_folder_unavailable" => {
            "The working folder is unavailable. Open a terminal in an accessible folder and try again."
        }
        "workbench_helper_folder_encoding" => {
            "The agent working folder needs a UTF-8 path. Open a terminal in a different folder and try again."
        }
        "workbench_helper_busy" => {
            "A Workbench helper is already open for this project. Use it or close its terminal and try again."
        }
        "admin_no_local_desktop" => {
            "Open a terminal on this computer's graphical desktop and run airk workbench --web there. For this terminal, use airk workbench."
        }
        "admin_launch_refused" => {
            "The service refused browser entry. Run airk service status, then try again."
        }
        "workbench_helper_connection"
        | "Workbench service hello absent"
        | "Workbench service hello refused"
        | "Workbench service exited" => {
            "The connection to Workbench ended before it was ready. Run airk service status, then try again."
        }
        _ => {
            let code = if code.len() <= 64
                && code
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
            {
                code.as_str()
            } else {
                "workbench_helper_unavailable"
            };
            return unavailable(
                cx,
                code,
                &format!(
                    "The Workbench helper could not start ({code}). Run airk service status, then try again, or use airk workbench in this terminal."
                ),
            );
        }
    };
    unavailable(cx, &code, message)
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn web_error_code(error: &anyhow::Error) -> String {
    use std::io::ErrorKind;
    let stage = error.to_string();
    if matches!(
        stage.as_str(),
        "workbench_helper_health_unavailable" | "workbench_helper_connection"
    ) && let Some(io) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>())
    {
        match io.kind() {
            ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
                return "service_unavailable".into();
            }
            ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected
            | ErrorKind::UnexpectedEof
            | ErrorKind::BrokenPipe => return "service_channel_disconnected".into(),
            _ => {}
        }
    }
    stage
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn open(_: &mut Context, _: Selection, _: Option<airk_core::index_catalog::QueryProjectId>) -> u8 {
    crate::workbench::open()
}

fn record_owner(cx: &mut Context, selection: &Selection) -> u8 {
    let control = match super::control(cx, selection) {
        Ok(control) => control,
        Err(code) => return code,
    };
    let bytes = match super::bounded(cx.io.stdin, 32 * 1024) {
        Ok(bytes) => bytes,
        Err(error) => return fail(cx, &error),
    };
    let request = match airk_core::workbench_records::require_unique_json_keys(&bytes)
        .map_err(anyhow::Error::from)
        .and_then(|()| serde_json::from_slice(&bytes).map_err(Into::into))
    {
        Ok(request) => request,
        Err(error) => return usage(cx, &format!("Invalid Workbench record request: {error}")),
    };
    match crate::service::request(
        &control,
        airk_core::service::ControlMethod::WorkbenchRecordsOwner { request },
        super::VERSION,
    ) {
        Ok(ControlResponse::WorkbenchRecords { result }) => match cx.output {
            Output::Json => json_line(cx, &result),
            Output::Text => {
                for notice in super::case::snapshot_notices(&result) {
                    let write = writeln!(cx.io.stderr, "{}", record_text::safe(&notice, false));
                    let status = super::written(cx, write);
                    if status != ExitClass::Success.code() {
                        return status;
                    }
                }
                print_json(cx, &result)
            }
        },
        Ok(other) => fail(cx, &crate::service::refusal(&other)),
        Err(error) => fail(cx, &error),
    }
}

fn citation(
    cx: &mut Context,
    selection: Selection,
    action: crate::workbench::CitationCommand,
) -> u8 {
    use crate::workbench::CitationCommand::{Open, Snapshot, Verify};
    use serde_json::json;
    let (source, tool, mut args) = match action {
        Snapshot { path, known_hash } => {
            if !selection.root_explicit {
                return usage(cx, "citation snapshot requires an explicit source --root");
            }
            return match citation_snapshot(&selection.root, &path, known_hash) {
                Ok(content) => json_line(cx, &json!({"content": content})),
                Err(error) => fail(
                    cx,
                    &ErrorLine::new(
                        ExitClass::Refused,
                        "citation_snapshot_unavailable",
                        false,
                        &error.to_string(),
                    ),
                ),
            };
        }
        Open {
            source,
            start_line,
            end_line,
        } => {
            if end_line < start_line {
                return fail(
                    cx,
                    &ErrorLine::new(
                        ExitClass::Usage,
                        "invalid_citation",
                        false,
                        "A citation's end line must be at or after its start line.",
                    ),
                );
            }
            (
                source,
                "airk_read_file",
                json!({
                    "start_line":start_line,"end_line":end_line,"max_bytes":8192,"verification":"report"
                }),
            )
        }
        Verify {
            source,
            require_match,
        } => (
            source,
            "airk_file_info",
            json!({"verification":if require_match {"require"} else {"report"}}),
        ),
    };
    args["path"] = json!(source.path);
    args["revision"] = json!(source.revision);
    args["known_hash"] = json!(source.known_hash);
    args["follow_moves"] = json!(false);
    let Value::Object(args) = args else {
        unreachable!("citation arguments are an object")
    };
    open_call(
        cx,
        &selection,
        tool.into(),
        args,
        ToolSelection::Open {
            index_ids: vec![source.index.to_string()],
            index_set_ids: Vec::new(),
            workspace: None,
        },
        ReadProjection::Citation {
            index: source.index,
            revision: source.revision,
            hash: source.known_hash,
        },
    )
}

fn citation_snapshot(
    root: &Path,
    relative: &str,
    expected: airk_core::identity::Sha256Digest,
) -> anyhow::Result<String> {
    use anyhow::{Context, ensure};
    use sha2::{Digest, Sha256};
    const MAX_BYTES: u64 = 1024 * 1024;
    airk_core::index_catalog::relative_path(relative, false)?;
    ensure!(
        !relative.chars().any(char::is_control),
        "invalid source locator"
    );
    let relative = Path::new(relative);
    let parent = relative.parent().context("missing source parent")?;
    let name = relative.file_name().context("missing source file")?;
    let directory = airk_process::directory::OpenedDirectory::open(&root.join(parent))
        .context("could not pin the cited source directories")?;
    let file = directory
        .open_regular_file(name)
        .context("could not pin the cited source file")?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(
        (bytes.len() as u64) <= MAX_BYTES,
        "cited source exceeds the snapshot limit"
    );
    ensure!(
        airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(&bytes).into()) == expected,
        "saved source differs from the recorded citation"
    );
    String::from_utf8(bytes).context("cited source is not UTF-8 text")
}

pub(super) fn citation_response(
    cx: &mut Context,
    response: ControlResponse,
    index: airk_core::index_catalog::IndexId,
    revision: airk_core::identity::RevisionToken,
    hash: airk_core::identity::Sha256Digest,
) -> u8 {
    let refused = match &response {
        ControlResponse::ToolResult { result } if result["isError"] != true => {
            let value = native_body(result);
            let member = if value["schema"] == "airk.combined-read/1" {
                airk_core::combined_reads::shared_values::materialize_combined_member_result(
                    &value, index,
                )
                .ok()
            } else {
                Some(value.into_owned())
            };
            let bound = member.as_ref().is_some_and(|member| {
                let body = native_body(member);
                let read = &body["read"];
                let expected = serde_json::json!(hash);
                let matches = body["content_hash"] == expected
                    || body["hits"].as_array().is_some_and(|hits| {
                        !hits.is_empty()
                            && hits
                                .iter()
                                .all(|hit| hit["citation"]["content_hash"] == expected)
                    });
                read["status"] == "content"
                    && read["publication"]["token"] == serde_json::json!(revision)
                    && read["resolved_path"].is_string()
                    && read["requested_path"] == read["resolved_path"]
                    && matches
            });
            !bound
        }
        _ => false,
    };
    if refused {
        return fail(
            cx,
            &ErrorLine::new(
                ExitClass::Refused,
                "workbench_citation_unavailable",
                false,
                "The native result does not bind the cited publication, pathname and hash.",
            ),
        );
    }
    read_response(cx, response)
}

fn native_read(
    cx: &mut Context,
    selection: Selection,
    tool: &str,
    input: ReadInput,
    key: &str,
    value: Option<String>,
) -> u8 {
    let args = match value {
        Some(value) => {
            match serde_json::to_string(&std::collections::BTreeMap::from([(key, value)])) {
                Ok(args) => Some(args),
                Err(_) => return usage(cx, "invalid Workbench read arguments"),
            }
        }
        None => input.args,
    };
    let arguments = match crate::tools::read_arguments(args.as_deref(), input.args_file.as_deref())
    {
        Ok(arguments) => arguments,
        Err(error) => return usage(cx, &format!("{error:#}")),
    };
    scoped_read(cx, selection, tool, arguments, input.scope)
}

fn read_record(
    cx: &mut Context,
    selection: Selection,
    input: RecordReadInput,
    class: WorkReadClass,
    view: WorkView,
    cursor: Option<String>,
) -> u8 {
    let request = ReadWork {
        reference: WorkReadRef {
            class,
            id: input.id,
        },
        view: Some(view),
        limit: input.limit,
        max_bytes: input.max_bytes,
        cursor,
    };
    read_work(cx, selection, input.scope, request)
}

fn list_records(cx: &mut Context, selection: Selection, input: RecordListInput) -> u8 {
    let resolved = if cx.io.window.is_none() {
        let resolved =
            match super::scope_selection::catalog_for_record_list(cx, &selection, &input.scope) {
                Ok(resolved) => resolved,
                Err(error) => return fail(cx, &error),
            };
        Some(resolved)
    } else {
        None
    };
    let admitted = cx
        .io
        .window
        .as_deref()
        .and_then(|route| route.selection.as_ref());
    let projects = resolved
        .as_ref()
        .map(|scope| &scope.grant)
        .or(admitted)
        .map(|scope| scope.project_ids.as_slice());
    let project = match (selection.catalog_project, projects) {
        (Some(project), _) => project,
        (None, Some([project])) => *project,
        _ => return fail(cx, &super::scope_selection::catalog_scope_error()),
    };
    let request = input.options.request(project);
    let arguments = match serde_json::to_value(request) {
        Ok(Value::Object(arguments)) => arguments,
        _ => return operation_failed(cx, "Could not encode the Workbench record request.".into()),
    };
    match resolved {
        Some(scope) => super::scope_selection::catalog_read(
            cx,
            scope,
            READ_WORK_TOOL,
            arguments,
            ReadProjection::Workbench,
        ),
        None => super::scope_selection::window_read(
            cx,
            &selection,
            READ_WORK_TOOL.into(),
            arguments,
            &input.scope,
            ReadProjection::Workbench,
        ),
    }
}

fn read_work(
    cx: &mut Context,
    selection: Selection,
    scope: ReadScope,
    request: impl serde::Serialize,
) -> u8 {
    let arguments = match serde_json::to_value(request) {
        Ok(Value::Object(arguments)) => arguments,
        _ => return operation_failed(cx, "Could not encode the Workbench record request.".into()),
    };
    scoped_read(cx, selection, READ_WORK_TOOL, arguments, scope)
}

pub(super) fn required_window_read(
    cx: &mut Context,
    selection: &Selection,
    tool: String,
    arguments: Map<String, Value>,
    expected: &str,
) -> u8 {
    let expected = match serde_json::from_str::<airk_core::service::WindowScopeSelection>(expected)
    {
        Ok(expected) => expected,
        Err(_) => return usage(cx, "Invalid required recipe window scope."),
    };
    if selection.project.is_some()
        || selection.catalog_project.is_some()
        || cx
            .io
            .window
            .as_ref()
            .and_then(|route| route.selection.as_ref())
            != Some(&expected)
    {
        return fail(
            cx,
            &ErrorLine::new(
                ExitClass::Refused,
                "window_scope_not_granted",
                false,
                "Apply the window's search scope before reading a Workbench recipe.",
            ),
        );
    }
    call(cx, selection, tool, arguments, ReadProjection::Workbench)
}

pub(super) fn required_window_grant(
    cx: &mut Context,
    selection: &Selection,
    tool: String,
    arguments: Map<String, Value>,
    expected: airk_core::identity::Sha256Digest,
) -> u8 {
    if selection.project.is_some()
        || selection.catalog_project.is_some()
        || cx.io.window.as_ref().and_then(|route| route.grant_anchor) != Some(expected)
    {
        return fail(
            cx,
            &ErrorLine::new(
                ExitClass::Refused,
                "window_scope_not_granted",
                false,
                "Apply the window's search scope before reading in Workbench.",
            ),
        );
    }
    call(cx, selection, tool, arguments, ReadProjection::Workbench)
}

pub(super) fn scoped_read(
    cx: &mut Context,
    selection: Selection,
    tool: &str,
    arguments: Map<String, Value>,
    scope: ReadScope,
) -> u8 {
    let no_open_selectors =
        scope.indexes.is_empty() && scope.sets.is_empty() && scope.workspace.is_none();
    let selectors;
    let projection = if tool == "airk_help" {
        selectors = help_selectors(&selection, &scope);
        if selectors.is_empty() {
            return call(
                cx,
                &selection,
                tool.into(),
                arguments,
                ReadProjection::Workbench,
            );
        }
        ReadProjection::ScopedHelp(&selectors)
    } else {
        ReadProjection::Workbench
    };
    if cx.io.window.is_some() {
        return super::scope_selection::window_read(
            cx,
            &selection,
            tool.into(),
            arguments,
            &scope,
            projection,
        );
    }
    if tool == READ_WORK_TOOL && no_open_selectors && selection.catalog_project.is_none() {
        return fail(
            cx,
            &ErrorLine::new(
                ExitClass::Refused,
                "workbench_record_scope_required",
                false,
                "Select one index with --index, --set or --workspace, select its catalog project with --project, or use an admitted I2 window.",
            ),
        );
    }
    let require_root = tool == "airk_help" && selection.root_explicit;
    if no_open_selectors && !require_root {
        match super::scope_selection::implicit_catalog(cx, &selection) {
            Ok(Some(scope)) => return scope.read(cx, tool, arguments, projection),
            Ok(None) => {}
            Err(code) => return code,
        }
    }
    if require_root
        || selection.catalog_project.is_some()
        || no_open_selectors && selection.project.is_none()
    {
        let resolved =
            match super::scope_selection::catalog_with_root(cx, &selection, &scope, require_root) {
                Ok(resolved) => resolved,
                Err(error) => return projection.fail(cx, error),
            };
        if record_read_requires_single_index(tool, &arguments) && resolved.indexes.len() != 1 {
            return fail(cx, &single_index_required());
        }
        return super::scope_selection::catalog_read(cx, resolved, tool, arguments, projection);
    }
    if no_open_selectors {
        if tool == READ_WORK_TOOL {
            return fail(cx, &super::scope_selection::catalog_scope_error());
        }
        return call(cx, &selection, tool.into(), arguments, projection);
    }
    let open = ToolSelection::Open {
        index_ids: scope.indexes,
        index_set_ids: scope.sets,
        workspace: scope.workspace,
    };
    open_call(cx, &selection, tool.into(), arguments, open, projection)
}

fn help_selectors(selection: &Selection, scope: &ReadScope) -> String {
    let mut flags = Vec::new();
    if selection.root_explicit {
        flags.push(format!("--root {:?}", selection.root));
    }
    if let Some(project) = selection.catalog_project {
        flags.push(format!("--project {project}"));
    }
    if let Some(binding) = selection.project {
        flags.push(format!("--service-project {binding}"));
    }
    flags.extend(
        scope
            .indexes
            .iter()
            .map(|index| format!("--index {index:?}")),
    );
    flags.extend(scope.sets.iter().map(|set| format!("--set {set:?}")));
    if let Some(workspace) = &scope.workspace {
        flags.push(format!("--workspace {workspace:?}"));
    }
    flags.join(" ")
}

pub(super) fn read_response(cx: &mut Context, response: ControlResponse) -> u8 {
    read_response_with_argument_guidance(cx, response, None)
}

pub(super) fn read_response_with_argument_guidance(
    cx: &mut Context,
    response: ControlResponse,
    argument_guidance: Option<&str>,
) -> u8 {
    let result = match response {
        ControlResponse::ToolResult { result } => result,
        ControlResponse::ToolCallFailed { message } => return operation_failed(cx, message),
        ControlResponse::Failure { code } if code == "workbench_single_index_required" => {
            return fail(cx, &single_index_required());
        }
        other => return fail(cx, &crate::service::refusal(&other)),
    };
    let body = native_body(&result);
    if matches!(cx.output, Output::Text)
        && let Some(observation) =
            airk_core::workbench_scoring::SearchScoring::from_tool_result(&result)
    {
        let _ = writeln!(cx.io.stderr, "{}", scoring_order_text(&observation, false));
    }
    let work = ReadWorkResponse::deserialize(body.as_ref()).ok();
    let project = ProjectWorkListResult::deserialize(body.as_ref()).ok();
    if matches!(cx.output, Output::Text)
        && result["isError"] == false
        && body["index_state"] == "unknown"
        && body["index_error"]["code"] == "memory_budget"
    {
        let _ = writeln!(
            cx.io.stderr,
            "{}",
            airk_core::service_resources::MEMORY_BUDGET_WAIT_MESSAGE
        );
    }
    let printed = match cx.output {
        Output::Json => json_line(cx, &result),
        Output::Text => match (&work, &project) {
            (Some(work), _) => record_text::render(cx, work),
            (_, Some(project)) => record_text::render_project(cx, project),
            _ => print_json(cx, &body),
        },
    };
    if printed != ExitClass::Success.code() {
        return printed;
    }
    if result["isError"] == true {
        let error = read_argument_refusal(&body, argument_guidance)
            .unwrap_or_else(|| native_read_failure(&body));
        return fail(cx, &error);
    }
    let refusal = match work {
        Some(ReadWorkResponse::Record(result)) => match result.result {
            ReadWorkOutcome::Page(_) => None,
            ReadWorkOutcome::Refused(refusal) => Some(refusal),
        },
        Some(ReadWorkResponse::List(result)) => match result.result {
            WorkListOutcome::Page(_) => None,
            WorkListOutcome::Refused(refusal) => Some(refusal),
        },
        None => project.and_then(|project| match project.result {
            ProjectWorkListOutcome::Page(_) => None,
            ProjectWorkListOutcome::Refused(refusal) => Some(refusal),
        }),
    };
    if let Some(refusal) = refusal {
        let (code, message) = match refusal {
            ReadRefusal::ByteLimit { .. } => {
                ("byte_limit", "Saved work exceeds the read byte budget.")
            }
            ReadRefusal::CursorExpired => {
                ("cursor_expired", "Saved work continuation has expired.")
            }
        };
        let mut error = ErrorLine::new(ExitClass::Refused, code, false, message);
        error.native = body.get("result").cloned();
        return fail(cx, &error);
    }
    printed
}

fn scoring_fallback(reason: airk_core::workbench_scoring::ReadRefusal) -> String {
    if reason == airk_core::workbench_scoring::ReadRefusal::TimedOut {
        return "missed its deadline (timed_out)".into();
    }
    let reason = serde_json::to_value(reason).unwrap_or(Value::Null);
    format!("was unavailable ({})", reason.as_str().unwrap_or("runtime"))
}

fn scoring_order_text(
    observation: &airk_core::workbench_scoring::SearchScoring,
    displayed: bool,
) -> String {
    use airk_core::workbench_scoring::{Availability, SearchScoring};
    match observation {
        SearchScoring::Ordinary { reason, .. } => {
            format!(
                "Showing ordinary order because local scoring {}.",
                scoring_fallback(*reason)
            )
        }
        SearchScoring::Scored {
            availability,
            ordinary_count,
            eligible_count,
            scored,
            scored_query_tokens,
            ..
        } => {
            let rows = scored
                .iter()
                .map(|row| format!("{} ({:.3})", row.ordinary_rank, row.score))
                .collect::<Vec<_>>()
                .join(", ");
            let mut text = format!(
                "Scored order · {} of {ordinary_count} passages · {}. Original positions and scores: {rows}.",
                scored.len(),
                match availability {
                    Availability::Verified => "Verified: matches this build's fingerprints",
                    other => other.label(),
                },
            );
            if !displayed {
                text.push_str(" Passage numbers refer to ordinary order.");
            }
            let mut shortened: Vec<_> = scored
                .iter()
                .enumerate()
                .filter_map(|(offset, row)| {
                    Some((
                        if displayed {
                            offset + 1
                        } else {
                            row.ordinary_rank
                        },
                        row.scored_passage_tokens?,
                    ))
                })
                .collect();
            shortened.sort_unstable();
            let shortened: Vec<_> = shortened
                .into_iter()
                .map(|(rank, tokens)| (format!("passage {rank}"), tokens))
                .collect();
            for note in airk_core::workbench_scoring::coverage_notes(
                airk_core::workbench_scoring::ScoringUse::Search,
                scored.len(),
                *eligible_count,
                &shortened,
                *scored_query_tokens,
            ) {
                text.push(' ');
                text.push_str(&note);
            }
            text
        }
    }
}

pub(super) fn native_body(result: &Value) -> Cow<'_, Value> {
    if let Some(body) = result
        .get("structuredContent")
        .filter(|body| body.is_object())
    {
        return Cow::Borrowed(body);
    }
    if let Some(body) = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str(text).ok())
    {
        return Cow::Owned(body);
    }
    Cow::Borrowed(result)
}

pub(super) fn read_argument_refusal(body: &Value, guidance: Option<&str>) -> Option<ErrorLine> {
    let guidance = guidance?;
    let mut error = native_read_failure(body);
    if error.code == "invalid_native_arguments" {
        error.message = guidance.into();
        Some(error)
    } else {
        None
    }
}

pub(super) fn native_read_failure(body: &Value) -> ErrorLine {
    let retry = airk_core::combined_reads::read_retry::validated_retry(body);
    let native = retry
        .as_ref()
        .and_then(|retry| body.pointer(&retry.result_pointer))
        .or_else(|| body.get("error").filter(|value| value.is_object()))
        .unwrap_or(body);
    let code = retry
        .as_ref()
        .map(|retry| retry.code.as_str())
        .or_else(|| native.get("code").and_then(Value::as_str))
        .unwrap_or("tool_failed")
        .to_ascii_lowercase();
    let retryable = retry.is_some() || native["retryable"] == true;
    let mut line = ErrorLine::new(
        ExitClass::Refused,
        &code,
        retryable,
        native
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Workbench read refused. See the native result."),
    );
    if line.validate().is_err() {
        line.code = "tool_failed".into();
    }
    line.retry_after_ms = retry
        .as_ref()
        .map(|retry| retry.retry_after_ms)
        .or_else(|| native.get("retry_after_ms").and_then(Value::as_u64));
    line.native = Some(native.clone());
    line
}

fn unavailable(cx: &mut Context, code: &str, message: &str) -> u8 {
    fail(
        cx,
        &ErrorLine::new(ExitClass::UnsupportedCapability, code, false, message),
    )
}

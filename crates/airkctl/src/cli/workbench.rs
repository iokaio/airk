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
        READ_WORK_TOOL, ReadRefusal, ReadWork, ReadWorkOutcome, ReadWorkResponse, WorkList,
        WorkListOutcome, WorkListView, WorkReadClass, WorkReadRef, WorkView,
    },
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::borrow::Cow;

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
            scoped_read(cx, selection, "airk_status", arguments, input.scope)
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
    use airk_core::workbench_scoring::ScoringUse;
    let control = match super::control(cx, selection) {
        Ok(control) => control,
        Err(code) => return code,
    };
    match action {
        ScoringCommand::On { screen_context } | ScoringCommand::Off { screen_context } => {
            let purpose = if screen_context {
                ScoringUse::ScreenContext
            } else {
                ScoringUse::Search
            };
            let result = if matches!(action, ScoringCommand::On { .. }) {
                confirm_scoring_download(cx, &control, purpose)
            } else {
                disable_scoring(cx, &control, purpose)
            };
            match result {
                Ok(()) => ExitClass::Success.code(),
                Err(error) => fail(cx, &error),
            }
        }
        other => match other
            .request()
            .map(|request| scoring_status(&control, request))
        {
            Some(Ok(status)) => match cx.output {
                Output::Json => json_line(cx, &status),
                Output::Text => {
                    if let Err(error) = scoring_console_status(cx, &status) {
                        return fail(cx, &error);
                    }
                    match serde_json::to_value(status) {
                        Ok(value) => print_json(cx, &value),
                        Err(error) => fail(cx, &crate::registration::failed(&error.to_string())),
                    }
                }
            },
            Some(Err(error)) => fail(cx, &error),
            None => unreachable!("interactive scoring handled above"),
        },
    }
}

fn scoring_status(
    control: &std::path::Path,
    request: airk_core::workbench_scoring::Request,
) -> Result<airk_core::workbench_scoring::Status, crate::contract::ErrorLine> {
    use airk_core::service::ControlMethod;
    match crate::service::request(
        control,
        ControlMethod::WorkbenchScoring { request },
        super::VERSION,
    )? {
        ControlResponse::WorkbenchScoring { scoring } => Ok(scoring),
        response => Err(crate::service::refusal(&response)),
    }
}

fn scoring_download_question(
    status: &airk_core::workbench_scoring::Status,
) -> Result<String, crate::contract::ErrorLine> {
    let offer = status
        .download
        .as_ref()
        .ok_or_else(|| crate::registration::failed("No local scoring model is offered."))?;
    Ok(format!(
        "Download {} ({} bytes)? Optional local scoring may use your GPU. Selected adapter: {}. Reranking results may vary with the query, indexed content, and scoring model. Type Download or press Enter to cancel.",
        offer.model, offer.bytes, offer.adapter,
    ))
}

fn confirmed_scoring_download(
    status: airk_core::workbench_scoring::Status,
    purpose: airk_core::workbench_scoring::ScoringUse,
    choice: &str,
) -> Option<airk_core::workbench_scoring::Request> {
    if !choice.trim().eq_ignore_ascii_case("download") || status.download.is_none() {
        return None;
    }
    Some(airk_core::workbench_scoring::Request::Enable {
        expected_revision: status.configuration_revision,
        profile_sha256: status.offer?,
        purpose,
    })
}

fn confirm_scoring_download(
    cx: &mut Context,
    control: &std::path::Path,
    purpose: airk_core::workbench_scoring::ScoringUse,
) -> Result<(), crate::contract::ErrorLine> {
    use airk_core::workbench_scoring::Request;
    use std::io::IsTerminal;
    if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
        return Err(crate::registration::failed(
            "Scoring download requires a visible owner confirmation.",
        ));
    }
    let status = scoring_status(control, Request::Status)?;
    writeln!(cx.io.stderr, "{}", scoring_download_question(&status)?)
        .map_err(|error| crate::registration::failed(&error.to_string()))?;
    let choice = chat::read_line(cx.io.stdin)
        .map_err(|error| crate::registration::failed(&error.to_string()))?
        .unwrap_or_default();
    if let Some(request) = confirmed_scoring_download(status, purpose, &choice) {
        let status = scoring_status(control, request)?;
        scoring_console_status(cx, &status)?;
    }
    Ok(())
}

fn disable_scoring(
    cx: &mut Context,
    control: &std::path::Path,
    purpose: airk_core::workbench_scoring::ScoringUse,
) -> Result<(), crate::contract::ErrorLine> {
    use airk_core::{
        agent_assist::settings::{SettingChange, SettingsApply},
        service::ControlMethod,
        workbench_scoring::{AcquisitionPhase, Request},
    };
    use std::io::IsTerminal;
    let status = scoring_status(control, Request::Status)?;
    let request = SettingsApply {
        expected_revision: status.configuration_revision,
        section: String::new(),
        changes: vec![SettingChange {
            key: purpose.key().into(),
            value: Some(Value::Bool(false)),
        }],
        restore_all: false,
        remove_section: false,
    };
    let response = crate::service::request(
        control,
        ControlMethod::AgentSettingsApplyOwner { request },
        super::VERSION,
    )?;
    if !matches!(response, ControlResponse::AgentSettings { .. }) {
        return Err(crate::service::refusal(&response));
    }
    let status = scoring_status(control, Request::Status)?;
    scoring_console_status(cx, &status)?;
    if !(status.search_enabled || status.screen_context_enabled)
        && status
            .acquisition
            .is_some_and(|state| state.phase == AcquisitionPhase::Ready)
        && let Some(profile_sha256) = status.offer
        && std::io::stdin().is_terminal()
        && std::io::stderr().is_terminal()
    {
        writeln!(
            cx.io.stderr,
            "Type Remove to delete the local scoring model, or press Enter to keep it."
        )
        .map_err(|error| crate::registration::failed(&error.to_string()))?;
        let choice = chat::read_line(cx.io.stdin)
            .map_err(|error| crate::registration::failed(&error.to_string()))?
            .unwrap_or_default();
        if choice.trim().eq_ignore_ascii_case("remove") {
            scoring_status(
                control,
                Request::Remove {
                    expected_revision: status.configuration_revision,
                    profile_sha256,
                },
            )?;
        }
    }
    Ok(())
}

fn scoring_console_status(
    cx: &mut Context,
    status: &airk_core::workbench_scoring::Status,
) -> Result<(), crate::contract::ErrorLine> {
    use airk_core::workbench_scoring::{AcquisitionPhase, Availability};
    let label = if !status.search_enabled && !status.screen_context_enabled {
        "Local scoring is off."
    } else {
        match status.acquisition.map(|state| state.phase) {
            Some(AcquisitionPhase::Running) => {
                "Downloading local scoring. Search uses ordinary results until the model is ready."
            }
            Some(AcquisitionPhase::Ready) => Availability::Verified.label(),
            Some(AcquisitionPhase::Failed) => {
                "The local scoring download failed. Search uses ordinary results."
            }
            _ => "The local scoring model is absent. Search uses ordinary results.",
        }
    };
    writeln!(cx.io.stderr, "{label}")
        .map_err(|error| crate::registration::failed(&error.to_string()))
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
    match crate::workbench::open_browser(&control, project, super::VERSION) {
        Ok(()) => 0,
        #[cfg(target_os = "linux")]
        Err(error) if error.is::<airk_process::unix_peer::SocketPeerProofUnavailable>() => {
            unavailable(
                cx,
                "workbench_helper_peer_proof_unavailable",
                "The Linux kernel cannot attest to the browser helper's socket peer.",
            )
        }
        Err(_) => unavailable(
            cx,
            "workbench_helper_unavailable",
            "Could not register a local Workbench helper. Open from a catalog project or name it with --project.",
        ),
    }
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
    use crate::workbench::CitationCommand::{Open, Verify};
    use serde_json::json;
    let (source, tool, mut args) = match action {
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
        let resolved = match super::scope_selection::catalog(cx, &selection, &input.scope) {
            Ok(resolved) => resolved,
            Err(error) => return fail(cx, &error),
        };
        if resolved.indexes.len() != 1 {
            return fail(cx, &single_index_required());
        }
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
    let request = WorkList {
        view: WorkListView::List,
        project_id: project,
        classes: (!input.classes.is_empty())
            .then(|| input.classes.into_iter().map(WorkReadClass::from).collect()),
        retention: input.retention.map(Into::into),
        limit: input.limit,
        max_bytes: input.max_bytes,
        cursor: input.cursor,
    };
    let arguments = match serde_json::to_value(request) {
        Ok(Value::Object(arguments)) => arguments,
        _ => return operation_failed(cx, "Could not encode the Workbench record request.".into()),
    };
    match resolved {
        Some(scope) => super::scope_selection::catalog_read(cx, scope, READ_WORK_TOOL, arguments),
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

pub(super) fn scoped_read(
    cx: &mut Context,
    selection: Selection,
    tool: &str,
    arguments: Map<String, Value>,
    scope: ReadScope,
) -> u8 {
    let projection = ReadProjection::Workbench;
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
    let no_open_selectors =
        scope.indexes.is_empty() && scope.sets.is_empty() && scope.workspace.is_none();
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
    if selection.catalog_project.is_some() || no_open_selectors && selection.project.is_none() {
        let resolved = match super::scope_selection::catalog(cx, &selection, &scope) {
            Ok(resolved) => resolved,
            Err(error) => return fail(cx, &error),
        };
        if tool == READ_WORK_TOOL && resolved.indexes.len() != 1 {
            return fail(cx, &single_index_required());
        }
        return super::scope_selection::catalog_read(cx, resolved, tool, arguments);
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

pub(super) fn read_response(cx: &mut Context, response: ControlResponse) -> u8 {
    let result = match response {
        ControlResponse::ToolResult { result } => result,
        ControlResponse::ToolCallFailed { message } => return operation_failed(cx, message),
        ControlResponse::Failure { code } if code == "workbench_single_index_required" => {
            return fail(cx, &single_index_required());
        }
        other => return fail(cx, &crate::service::refusal(&other)),
    };
    let body = native_body(&result);
    if matches!(cx.output, Output::Text) {
        let printed = print_scoring_order(cx, &result);
        if printed != ExitClass::Success.code() {
            return printed;
        }
    }
    let work = ReadWorkResponse::deserialize(body.as_ref()).ok();
    let printed = match cx.output {
        Output::Json => json_line(cx, &result),
        Output::Text => match &work {
            Some(work) => record_text::render(cx, work),
            None => print_json(cx, &body),
        },
    };
    if printed != ExitClass::Success.code() {
        return printed;
    }
    if result["isError"] == true {
        return fail(cx, &native_read_failure(&body));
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
        None => None,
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

fn print_scoring_order(cx: &mut Context, result: &Value) -> u8 {
    use airk_core::workbench_scoring::SearchScoring;
    let Some(observation) = SearchScoring::from_tool_result(result) else {
        return ExitClass::Success.code();
    };
    let line = match observation {
        SearchScoring::Ordinary { reason, .. } => {
            let code = serde_json::to_value(reason).unwrap_or(Value::Null);
            format!(
                "Ordinary results · scoring fallback: {}",
                code.as_str().unwrap_or("runtime")
            )
        }
        SearchScoring::Scored {
            availability,
            ordinary_count,
            scored,
            ..
        } => {
            let rows = scored
                .iter()
                .map(|row| format!("{} ({:.3})", row.ordinary_rank, row.score))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "Scored order · {} of {ordinary_count} passages · {}. Original positions and scores: {rows}. The complete ordinary result follows.",
                scored.len(),
                availability.label(),
            )
        }
    };
    let written_line = writeln!(cx.io.stdout, "{line}");
    super::written(cx, written_line)
}

fn native_body(result: &Value) -> Cow<'_, Value> {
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

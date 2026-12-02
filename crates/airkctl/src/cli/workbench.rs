// SPDX-License-Identifier: Apache-2.0
//! Workbench command projections over the existing CLI and native owners.
use super::{
    Command, Context, Output, ReadProjection, Selection, ServiceCommand, call, dispatch, fail,
    json_line, open_call, operation_failed, print_json, usage,
};
use crate::{
    contract::{ErrorLine, ExitClass},
    workbench::{Command as WorkbenchCommand, IndexCommand, ReadInput},
};
use airk_core::service::{ControlResponse, ToolSelection};
use serde_json::Value;
use std::borrow::Cow;

mod chat;
#[cfg(test)]
mod tests;

pub(super) fn run(cx: &mut Context, selection: Selection, action: WorkbenchCommand) -> u8 {
    match action {
        WorkbenchCommand::Open => crate::workbench::open(),
        WorkbenchCommand::Clients => crate::workbench::clients(cx.io.stdout),
        WorkbenchCommand::Agent { action } => crate::workbench::agent(action, cx.io.stdout),
        WorkbenchCommand::Search { query, input } => {
            native_read(cx, selection, "airk_search", input, "query", query)
        }
        WorkbenchCommand::Find { query, input } => {
            native_read(cx, selection, "airk_find_code", input, "query", query)
        }
        WorkbenchCommand::Related { input } => {
            native_read(cx, selection, "airk_related_code", input, "", None)
        }
        WorkbenchCommand::Trail { input } => native_read(
            cx,
            selection,
            airk_core::workbench_records::reads::TRAIL_QUERY_TOOL,
            input,
            "",
            None,
        ),
        WorkbenchCommand::ReadWork { input } => native_read(
            cx,
            selection,
            airk_core::workbench_records::reads::READ_WORK_TOOL,
            input,
            "",
            None,
        ),
        WorkbenchCommand::Help { topic, input } => {
            native_read(cx, selection, "airk_help", input, "topic", topic)
        }
        WorkbenchCommand::Index { action } => match action {
            IndexCommand::Status { input } => {
                native_read(cx, selection, "airk_status", input, "", None)
            }
            IndexCommand::Pause => dispatch(cx, Command::Pause, selection),
            IndexCommand::Resume => dispatch(cx, Command::Resume, selection),
            IndexCommand::Watch { mode } => dispatch(cx, Command::Watch { mode }, selection),
        },
        WorkbenchCommand::Service {
            action: crate::workbench::ServiceCommand::Status,
        } => dispatch(
            cx,
            Command::Service {
                action: ServiceCommand::Status { runtime_dir: None },
            },
            selection,
        ),
        WorkbenchCommand::Records {
            action: crate::workbench::RecordsCommand::Settings,
        } => unavailable(
            cx,
            "workbench_record_policy_unavailable",
            "The native service has not exposed Workbench record policy.",
        ),
        WorkbenchCommand::Chat { plain, binding } => chat::run(cx, selection, plain, binding),
        WorkbenchCommand::Preview {
            binding,
            prompt_file,
        } => chat::preview(cx, binding, prompt_file),
        WorkbenchCommand::Send { preview_file } => {
            drop(preview_file);
            chat::owner_unavailable(cx)
        }
    }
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
    let projection = ReadProjection::Workbench;
    if input.indexes.is_empty() && input.sets.is_empty() && input.workspace.is_none() {
        return call(cx, &selection, tool.into(), arguments, projection);
    }
    let open = ToolSelection::Open {
        index_ids: input.indexes,
        index_set_ids: input.sets,
        workspace: input.workspace,
    };
    open_call(cx, &selection, tool.into(), arguments, open, projection)
}

pub(super) fn read_response(cx: &mut Context, response: ControlResponse) -> u8 {
    let result = match response {
        ControlResponse::ToolResult { result } => result,
        ControlResponse::ToolCallFailed { message } => return operation_failed(cx, message),
        other => return fail(cx, &crate::service::refusal(&other)),
    };
    let body = native_body(&result);
    let printed = match cx.output {
        Output::Json => json_line(cx, &result),
        Output::Text => print_json(cx, &body),
    };
    if printed != ExitClass::Success.code() || result["isError"] != true {
        return printed;
    }
    fail(cx, &native_read_failure(&body))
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

fn native_read_failure(body: &Value) -> ErrorLine {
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

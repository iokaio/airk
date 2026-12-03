// SPDX-License-Identifier: Apache-2.0
//! One-shot CLI projection of the exact native scope selection used by Workbench.
use super::{Context, ReadProjection, VERSION, WindowRoute, call_resolved, fail, json_line, usage};
use airk_core::{
    identity::Incarnation,
    index_catalog::{CatalogRevision, IndexId, QueryProjectId},
    service::{ControlMethod, ControlResponse, ToolSelection, WindowScopeSelection},
};
use std::path::PathBuf;

#[derive(clap::Args)]
pub(super) struct SelectionArgs {
    /// Catalog namespace shown by the index library.
    #[arg(long)]
    namespace: Incarnation,
    /// Exact catalog revision the indexes and sets were selected from.
    #[arg(long)]
    revision: u64,
    /// Selected index ID (repeatable, in the order selected).
    #[arg(long = "index", required = true)]
    indexes: Vec<IndexId>,
    /// Selected index set ID (repeatable, in the order selected).
    #[arg(long = "set", required = true)]
    sets: Vec<QueryProjectId>,
    /// Optionally run a native read under the exact selection.
    #[arg(long)]
    tool: Option<String>,
    /// Complete native tool argument object.
    #[arg(long, requires = "tool", conflicts_with = "args_file")]
    args: Option<String>,
    /// Read the complete native tool argument object from a JSON file.
    #[arg(long, requires = "tool")]
    args_file: Option<PathBuf>,
}

pub(super) fn run(cx: &mut Context, control: PathBuf, request: SelectionArgs) -> u8 {
    let Ok(revision) = CatalogRevision::try_from(request.revision) else {
        return usage(cx, "Invalid catalog revision");
    };
    let arguments =
        match crate::tools::read_arguments(request.args.as_deref(), request.args_file.as_deref()) {
            Ok(arguments) => arguments,
            Err(error) => return usage(cx, &format!("{error:#}")),
        };
    let (window_id, lease, instance) = match crate::service::request(
        &control,
        ControlMethod::WindowOpen {
            label: "CLI scope selection".into(),
            owner_pid: std::process::id(),
        },
        VERSION,
    ) {
        Ok(ControlResponse::WindowOpened {
            window_id,
            lease,
            service_instance,
            ..
        }) => (window_id, lease, service_instance),
        Ok(other) => return fail(cx, &crate::service::refusal(&other)),
        Err(error) => return fail(cx, &error),
    };
    let selection = WindowScopeSelection {
        namespace: request.namespace,
        expected_catalog_revision: revision,
        index_ids: request.indexes,
        project_ids: request.sets,
    };
    let reply = crate::service::request_fenced(
        &control,
        ControlMethod::WindowScopeGrant {
            window_id,
            lease: lease.clone(),
            selection: selection.clone(),
        },
        VERSION,
        Some(instance),
    );
    let output = match reply {
        Ok(response @ ControlResponse::WindowScopeGranted { .. }) => match request.tool {
            None => json_line(cx, &response),
            Some(tool) => {
                let mut route = WindowRoute {
                    window_id,
                    lease: lease.clone(),
                    instance,
                    selection: Some(selection),
                    refused: None,
                };
                let mut io = super::Io {
                    read_attempt: cx.io.read_attempt.clone(),
                    stdin: cx.io.stdin,
                    stdout: cx.io.stdout,
                    stderr: cx.io.stderr,
                    full_responses: cx.io.full_responses,
                    window: Some(&mut route),
                };
                let mut scoped = Context {
                    output: cx.output,
                    io: &mut io,
                };
                call_resolved(
                    &mut scoped,
                    control.clone(),
                    ToolSelection::Window {
                        window_id,
                        lease: lease.clone(),
                    },
                    tool,
                    arguments,
                    ReadProjection::Workbench,
                )
            }
        },
        Ok(other) => fail(cx, &crate::service::refusal(&other)),
        Err(error) => fail(cx, &error),
    };
    // A one-shot selection does not outlive the invocation. Close the native
    // window even when the grant or read refused, and fence cleanup to its owner.
    let closed = crate::service::request_fenced(
        &control,
        ControlMethod::WindowClose { window_id, lease },
        VERSION,
        Some(instance),
    );
    match (output, closed) {
        (0, Ok(ControlResponse::WindowClosed {})) => 0,
        (0, Ok(other)) => fail(cx, &crate::service::refusal(&other)),
        (0, Err(error)) => fail(cx, &error),
        (code, _) => code,
    }
}

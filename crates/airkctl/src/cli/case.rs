// SPDX-License-Identifier: Apache-2.0
//! Foreground case witness. The resident owner retains and qualifies the result.
use super::{Context, ErrorLine, ExitClass, Output, Selection, fail, json_line};
use airk_core::{
    index_catalog::{IndexId, QueryProjectId},
    service::{ControlMethod, ControlResponse, WindowScopeSelection},
    workbench_records::{
        CaseRefusal, DispositionAction, DispositionCitation, ProjectDispositionOutcome,
        ProjectDispositionRequest, SnapshotStatus, WorkbenchId, transfer::owner,
    },
};
use clap::Subcommand;
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Run one version 1 case. Read the reviewed declaration as JSON on stdin.
    Run,
    /// Read one case receipt. Pass the current project, index and scope selection as JSON on stdin.
    Show { run_id: WorkbenchId },
}

pub(super) fn run(cx: &mut Context, selection: Selection, action: Command) -> u8 {
    match action {
        Command::Show { run_id } => show(cx, &selection, run_id),
        Command::Run => match execute(cx, &selection) {
            Ok(run_id) if cx.output == Output::Json => {
                json_line(cx, &json!({"status":"recorded","run_id":run_id}))
            }
            Ok(run_id) => {
                let _ = writeln!(cx.io.stdout, "Witnessed run {run_id}");
                ExitClass::Success.code()
            }
            Err(reason) => fail(
                cx,
                &ErrorLine::new(ExitClass::Refused, reason.code(), false, detail(reason)),
            ),
        },
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShowSelection {
    project_id: QueryProjectId,
    index_id: IndexId,
    selection: WindowScopeSelection,
}

fn show(cx: &mut Context, selection: &Selection, run_id: WorkbenchId) -> u8 {
    use std::io::Read;
    let mut bytes = Vec::new();
    let limit = airk_ipc::workbench_recording::MAX_FRAME_BYTES;
    if cx
        .io
        .stdin
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > limit
    {
        return super::usage(
            cx,
            "Provide a bounded project case selection as JSON on stdin.",
        );
    }
    if airk_core::workbench_records::require_unique_json_keys(&bytes).is_err() {
        return super::usage(
            cx,
            "The project case selection contains invalid or duplicate JSON keys.",
        );
    }
    let Ok(scope) = serde_json::from_slice::<ShowSelection>(&bytes) else {
        return super::usage(
            cx,
            "Provide project_id, index_id and the current window scope selection.",
        );
    };
    let root = match super::control(cx, selection) {
        Ok(root) => root,
        Err(status) => return status,
    };
    let request = owner::Request::ProjectDisposition {
        project: scope.project_id,
        window: None,
        request: Box::new(ProjectDispositionRequest {
            id: run_id,
            index_id: scope.index_id,
            selection: scope.selection,
            request: DispositionAction::ReadCaseRun { run_id },
        }),
    };
    match crate::service::request(
        &root,
        ControlMethod::WorkbenchRecordsOwner { request },
        super::VERSION,
    ) {
        Ok(ControlResponse::WorkbenchRecords { result }) => match cx.output {
            Output::Json => json_line(cx, &result),
            Output::Text => {
                for notice in snapshot_notices(&result) {
                    let _ = writeln!(
                        cx.io.stderr,
                        "{}",
                        super::workbench::record_text::safe(&notice, false)
                    );
                }
                let _ = writeln!(
                    cx.io.stdout,
                    "{}",
                    serde_json::to_string_pretty(&result).unwrap_or_default()
                );
                ExitClass::Success.code()
            }
        },
        Ok(other) => fail(cx, &crate::service::refusal(&other)),
        Err(error) => fail(cx, &error),
    }
}

pub(super) fn snapshot_notice(status: SnapshotStatus) -> Option<&'static str> {
    match status {
        SnapshotStatus::Current => None,
        SnapshotStatus::Changed => Some("May be out of date"),
        SnapshotStatus::CouldNotVerify => Some("May be out of date · Could not verify"),
    }
}

pub(super) fn snapshot_notices(value: &serde_json::Value) -> Vec<String> {
    use ProjectDispositionOutcome::*;
    match ProjectDispositionOutcome::deserialize(value) {
        Ok(Found { citations, .. }) => citations
            .into_iter()
            .filter_map(|citation| {
                let DispositionCitation::Available {
                    locator,
                    snapshot_status,
                    ..
                } = citation
                else {
                    return None;
                };
                Some(format!(
                    "{} · {}",
                    locator.source_relative_path,
                    snapshot_notice(snapshot_status)?
                ))
            })
            .collect(),
        Ok(EvidenceDetail {
            locator,
            snapshot_status,
            ..
        }) => snapshot_notice(snapshot_status)
            .map(|notice| format!("{} · {notice}", locator.source_relative_path))
            .into_iter()
            .collect(),
        Ok(
            CaseQualified { fixture_status, .. }
            | CaseAccepted { fixture_status, .. }
            | CaseFound { fixture_status, .. }
            | CaseRunDetail { fixture_status, .. },
        ) => fixture_status
            .and_then(snapshot_notice)
            .map(|notice| format!("Witnessed fixture · {notice}"))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn detail(reason: CaseRefusal) -> &'static str {
    match reason {
        CaseRefusal::CustodyUnavailable => "Verified process or file custody is unavailable.",
        CaseRefusal::BuildMismatch => "The executable differs from the reviewed build.",
        CaseRefusal::FixtureChanged => "The indexed fixture differs from the reviewed fixture.",
        CaseRefusal::FormatMismatch => "Version 1 supports Manuscript DOCX on stdout.",
        CaseRefusal::AssertionsMismatch => "Supply one required presence and one required absence.",
        CaseRefusal::OutputNotFromRun => "The native process did not return a witnessed document.",
        CaseRefusal::OutOfScope => "The case is outside the admitted project or index.",
        CaseRefusal::Stale => "Select the current project and fixture publication.",
        CaseRefusal::AssertionFailed => "A required assertion failed on the witnessed document.",
        CaseRefusal::NoWitnessedRun => "The verified service did not retain a case witness.",
    }
}

#[cfg(not(windows))]
fn execute(
    _: &mut Context,
    _: &Selection,
) -> Result<airk_core::workbench_records::WorkbenchId, CaseRefusal> {
    Err(CaseRefusal::CustodyUnavailable)
}

#[cfg(windows)]
fn execute(
    cx: &mut Context,
    selection: &Selection,
) -> Result<airk_core::workbench_records::WorkbenchId, CaseRefusal> {
    windows::execute(cx, selection.control.as_deref())
}

#[cfg(windows)]
mod windows;

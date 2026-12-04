// SPDX-License-Identifier: Apache-2.0
//! Foreground case witness. The resident owner retains and qualifies the result.
use super::{Context, ErrorLine, ExitClass, Output, Selection, fail, json_line};
use airk_core::workbench_records::CaseRefusal;
use clap::Subcommand;
use serde_json::json;

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Run one version 1 case. Read the reviewed declaration as JSON on stdin.
    Run,
}

pub(super) fn run(cx: &mut Context, selection: Selection, action: Command) -> u8 {
    match action {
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

fn detail(reason: CaseRefusal) -> &'static str {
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

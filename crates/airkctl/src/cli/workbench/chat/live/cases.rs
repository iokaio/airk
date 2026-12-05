// SPDX-License-Identifier: Apache-2.0
//! Bind an explicit QA decision to one native case qualification.
use super::{Chat, Context, ErrorLine, Panels, owner_error, search::SearchBinding, show_value};
use airk_core::{
    index_catalog::IndexId,
    service::{ControlMethod, ControlResponse},
    workbench_packet::EvidenceOrigin,
    workbench_records::{
        AssertionOutcome, CaseAvailability, CaseExpectation, CaseLiteral, CaseRunDeclaration,
        CaseSelection, CaseWitness, DispositionAction as Action, MANUSCRIPT_DOCX,
        ProjectDispositionOutcome as Row, ProjectDispositionRequest, SourceLocator, WorkbenchId,
        transfer::owner::{DispositionWindow, Request},
    },
};

#[derive(Default)]
pub(super) struct CaseReview {
    opened: Option<(IndexId, WorkbenchId, Box<CaseWitness>)>,
    qualified: Option<Qualification>,
    saved: Option<(IndexId, WorkbenchId, WorkbenchId)>,
    body: String,
    detail: String,
}

struct Qualification {
    case: CaseSelection,
    binding: SearchBinding,
    literals: [String; 2],
}

impl CaseReview {
    pub(super) fn qualified_view(&self) -> Option<(&str, &[String; 2])> {
        self.qualified
            .as_ref()
            .map(|q| (self.body.as_str(), &q.literals))
    }

    pub fn panel(&self) -> Panels {
        Panels {
            label: "Case decision",
            body: self.qualified.as_ref().map_or_else(|| self.body.clone(), |q| format!("Qualified · Both observations recorded\n{}\n\n{} · Expected present · Found\n{} · Expected absent · Absent\n\nA  Accept this case", self.body, q.literals[0], q.literals[1])),
            side: Some((if self.opened.is_some() || self.detail.starts_with("Output inspected") { "Typed receipt · Manuscript DOCX" } else { "Case details" }, self.detail.clone())),
            footer: Some(if self.qualified.is_some() { "A Accept case  F3 Full result  F1 Actions  PgUp/PgDn" } else { "F2 Run  F3 Full result  F1 Actions  PgUp/PgDn" }),
            ..Default::default()
        }
    }
}

fn input(message: &str) -> ErrorLine {
    owner_error("workbench_case_input_required", message)
}

pub(super) fn address(arg: &str) -> Result<(IndexId, WorkbenchId), ErrorLine> {
    let (index, id) = arg
        .split_once(' ')
        .ok_or_else(|| input("Enter the index and record ID."))?;
    Ok((
        index
            .parse()
            .map_err(|_| input("Enter a valid index ID."))?,
        id.trim()
            .parse()
            .map_err(|_| input("Enter a valid record ID."))?,
    ))
}

impl Chat {
    pub(super) fn disposition(
        &self,
        index: IndexId,
        id: WorkbenchId,
        action: Action,
    ) -> Result<Row, ErrorLine> {
        let authority = self.scope.authority();
        let scope = authority
            .scope
            .ok_or_else(|| input("Select a live project scope."))?;
        if !scope.selection.index_ids.contains(&index)
            || !scope.selection.project_ids.contains(&self.project.id)
        {
            return Err(owner_error(
                "workbench_disposition_out_of_scope",
                "Select the owning index in this project.",
            ));
        }
        let request = Request::ProjectDisposition {
            project: self.project.id,
            request: Box::new(ProjectDispositionRequest {
                selection: scope.selection.clone(),
                index_id: index,
                id,
                request: action,
            }),
            window: Some(DispositionWindow {
                id: authority.window_id,
                lease: authority.lease.clone(),
            }),
        };
        match self
            .scope
            .request(ControlMethod::WorkbenchRecordsOwner { request })?
        {
            ControlResponse::WorkbenchRecords { result } => serde_json::from_value(result)
                .map_err(|_| input("The record owner returned an unrecognized result.")),
            other => Err(crate::service::refusal(&other)),
        }
    }

    pub fn case_action(&mut self, cx: &mut Context, args: &str) -> Result<(), ErrorLine> {
        let (action, arg) = args.split_once(' ').unwrap_or((args, ""));
        let result = match action {
            "open" => {
                self.cases = Default::default();
                let (index, run_id) = address(arg)?;
                let result = self.disposition(index, run_id, Action::ReadCaseRun { run_id })?;
                if let Row::CaseRunDetail {
                    run_id: observed,
                    receipt,
                    availability: CaseAvailability::Qualified,
                    ..
                } = &result
                    && *observed == run_id
                    && receipt.project_id == self.project.id
                    && receipt.validate(run_id, index).is_ok()
                {
                    self.cases.opened = Some((index, run_id, receipt.clone()));
                }
                result
            }
            "check" => return self.qualify_case(cx, arg),
            "accept" => {
                let (id, by) = arg
                    .split_once(' ')
                    .ok_or_else(|| input("Enter a stable decision ID, author and note."))?;
                let id = id
                    .parse()
                    .map_err(|_| input("Enter a valid decision ID."))?;
                let (author, text) = by
                    .split_once('|')
                    .ok_or_else(|| input("Separate the author and note with |."))?;
                if author.trim().is_empty() || text.trim().is_empty() {
                    return Err(input("Enter the author and note."));
                }
                let Qualification { case, binding, .. } =
                    self.cases.qualified.take().ok_or_else(|| {
                        input("Check the build, fixture and both assertions before accepting.")
                    })?;
                binding.verify_scope(&self.scope.search_binding()?)?;
                let (index, run, _) = self
                    .cases
                    .opened
                    .as_ref()
                    .ok_or_else(|| input("Open the witnessed run first."))?;
                self.disposition(
                    *index,
                    id,
                    Action::AcceptCase {
                        run_id: *run,
                        case: Box::new(case),
                        author: author.trim().into(),
                        text: text.trim().into(),
                    },
                )?
            }
            "reopen" => {
                self.cases = Default::default();
                let (index, id) = address(arg)?;
                let result = self.disposition(index, id, Action::ReopenCase)?;
                if let Row::CaseFound {
                    id: found,
                    evidence_id,
                    ..
                } = &result
                    && *found == id
                {
                    self.cases.saved = Some((index, id, *evidence_id));
                }
                result
            }
            "note" | "receipt" if arg.is_empty() => {
                let (index, id, evidence) = self
                    .cases
                    .saved
                    .ok_or_else(|| input("Reopen the saved case first."))?;
                self.disposition(
                    index,
                    id,
                    Action::ReadCaseDetail {
                        record_id: if action == "note" { id } else { evidence },
                    },
                )?
            }
            _ => {
                return Err(input(
                    "Use /case open, check, accept, reopen, note or receipt.",
                ));
            }
        };
        self.cases.detail.clear();
        self.cases.body = match &result {
            Row::CaseRunDetail {
                run_id,
                receipt,
                availability,
                ..
            } => {
                self.cases.detail = format!(
                    "Output inspected\nRun {:.8} · output.docx\nSHA-256 {:.12}\nExit code {}",
                    run_id.to_string(),
                    receipt.output.content_sha256.to_string(),
                    receipt.exit_code
                );
                format!(
                    "Witnessed run · {:.8}\nBuild: {}\nFixture: {}\nFormat: Manuscript DOCX\n{}",
                    run_id.to_string(),
                    receipt.build.relative_path,
                    receipt.fixture.source_relative_path,
                    availability_label(availability)
                )
            }
            Row::CaseFound {
                recorded_by,
                retention,
                availability,
                ..
            } => {
                self.cases.detail="Use /case note to show the saved note.\nUse /case receipt to inspect the linked receipt.".into();
                format!(
                    "Saved case decision\nRecorded by {recorded_by}\nRetention: {retention:?}\n{}",
                    availability_label(availability)
                )
            }
            Row::CaseAccepted { id, retention, .. } => {
                format!("Case accepted\nSaved decision {id}\nRetention: {retention:?}")
            }
            Row::NoteDetail { text, .. } => format!("Saved note\n{text}"),
            other => result_message(other),
        };
        if let Some(notice) = fixture_notice(&result) {
            self.cases.body.push_str("\nWitnessed fixture · ");
            self.cases.body.push_str(notice);
        }
        show_value(cx, &result)
    }

    fn qualify_case(&mut self, cx: &mut Context, arg: &str) -> Result<(), ErrorLine> {
        self.cases.qualified = None;
        self.cases.detail.clear();
        let (index, run, witness) = self
            .cases
            .opened
            .as_ref()
            .ok_or_else(|| input("Open the witnessed run first."))?;
        let (index, run) = (*index, *run);
        let usage = || {
            input(
                "Enter an evidence number, build SHA-256 and fixture SHA-256, followed by | required literal | excluded literal.",
            )
        };
        let mut parts = arg.splitn(3, '|').map(str::trim);
        let mut ids = parts.next().unwrap_or_default().split_whitespace();
        let number: usize = ids.next().and_then(|n| n.parse().ok()).ok_or_else(usage)?;
        let build_sha = ids.next().and_then(|n| n.parse().ok()).ok_or_else(usage)?;
        let fixture_sha = ids.next().and_then(|n| n.parse().ok()).ok_or_else(usage)?;
        if ids.next().is_some() {
            return Err(usage());
        }
        let present = parts.next().ok_or_else(usage)?;
        let absent = parts.next().ok_or_else(usage)?;
        let binding = self.scope.search_binding()?;
        let item = number
            .checked_sub(1)
            .and_then(|n| self.draft.evidence.get(n))
            .filter(|i| !i.removed)
            .ok_or_else(|| input("Select indexed fixture evidence for the witnessed run."))?;
        let EvidenceOrigin::Source(source) = &item.origin else {
            return Err(input("Select indexed fixture evidence."));
        };
        if source.index_id != index || !binding.in_scope(source) {
            return Err(input(
                "Select fixture evidence from the owning index in this project.",
            ));
        }
        let mut build = witness.build.clone();
        build.artifact_sha256 = build_sha;
        let declaration = CaseRunDeclaration {
            selection: self
                .scope
                .authority()
                .scope
                .ok_or_else(usage)?
                .selection
                .clone(),
            project_id: self.project.id,
            index_id: index,
            build,
            fixture: SourceLocator {
                index_id: index,
                source_root_id: source.source_root_id,
                source_relative_path: source.source_relative_path.clone(),
                publication: witness.fixture.publication,
                content_sha256: Some(fixture_sha),
                lines: None,
            },
            format: MANUSCRIPT_DOCX.into(),
            assertions: [
                CaseLiteral {
                    expect: CaseExpectation::Present,
                    literal: present.into(),
                },
                CaseLiteral {
                    expect: CaseExpectation::Absent,
                    literal: absent.into(),
                },
            ],
        };
        let case = declaration.reviewed_case().map_err(|_| usage())?;
        let result = self.disposition(
            index,
            run,
            Action::QualifyCase {
                run_id: run,
                case: Box::new(case.clone()),
            },
        )?;
        if let Row::CaseQualified {
            run_id, case_id, ..
        } = &result
        {
            if *run_id != run
                || *case_id != case.case_id()
                || witness.case_id != *case_id
                || witness
                    .assertions
                    .iter()
                    .any(|c| c.outcome != AssertionOutcome::Passed)
            {
                return Err(input(
                    "The qualification differs from the reviewed receipt.",
                ));
            }
            self.cases.body = format!(
                "Build: {} @ {:.12}\nFixture: {} @ {:.12}",
                case.build.relative_path,
                build_sha.to_string(),
                case.fixture.source_relative_path,
                fixture_sha.to_string()
            );
            self.cases.detail = format!(
                "Output inspected\nRun {:.8} · output.docx\nSHA-256 {:.12}\nExit code {}\nScope: this build, fixture and format",
                run.to_string(),
                witness.output.content_sha256.to_string(),
                witness.exit_code
            );
            self.cases.qualified = Some(Qualification {
                case,
                binding,
                literals: [present.into(), absent.into()],
            });
            let raw = serde_json::to_string_pretty(witness).map_err(|_| super::output_error())?;
            super::console_write(writeln!(cx.io.stderr, "{raw}"))?;
        } else {
            self.cases.body = result_message(&result);
        }
        if let Some(notice) = fixture_notice(&result) {
            self.cases.body.push_str("\nWitnessed fixture · ");
            self.cases.body.push_str(notice);
        }
        show_value(cx, &result)
    }
}
fn fixture_notice(row: &Row) -> Option<&'static str> {
    match row {
        Row::CaseQualified { fixture_status, .. }
        | Row::CaseAccepted { fixture_status, .. }
        | Row::CaseFound { fixture_status, .. }
        | Row::CaseRunDetail { fixture_status, .. } => {
            (*fixture_status).and_then(crate::cli::case::snapshot_notice)
        }
        _ => None,
    }
}

fn availability_label(value: &CaseAvailability) -> String {
    match value {
        CaseAvailability::Qualified => "Native witness available".into(),
        CaseAvailability::Unavailable { reason } => crate::cli::case::detail(*reason).into(),
    }
}
fn result_message(row: &Row) -> String {
    match row {
        Row::CaseUnavailable { reason } => crate::cli::case::detail(*reason).into(),
        Row::Missing => "Saved case missing".into(),
        Row::Expired => "Saved case expired".into(),
        Row::RecordingOff => "Recording off · No decision saved".into(),
        _ => "Inspect the full native result with F3.".into(),
    }
}

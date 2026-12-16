// SPDX-License-Identifier: Apache-2.0
//! Bind an explicit QA decision to one native case qualification.
use super::{Chat, Context, ErrorLine, Panels, owner_error, search::SearchBinding, show_value};
use crate::cli::workbench::chat::id;
use airk_core::{
    index_catalog::IndexId,
    service::{ControlMethod, ControlResponse},
    workbench_packet::EvidenceOrigin,
    workbench_records::{
        AssertionOutcome, CaseAvailability, CaseExpectation, CaseLiteral, CaseRunDeclaration,
        CaseSelection, CaseWitness, DispositionAction as Action, MANUSCRIPT_DOCX,
        ProjectDispositionOutcome as Row, ProjectDispositionRequest, WorkbenchId,
        reads::WorkReadClass,
        transfer::owner::{DispositionWindow, Request},
    },
};
use std::{borrow::Cow, fmt::Write as _};

#[derive(Default)]
pub(super) struct CaseReview {
    opened: Option<(IndexId, WorkbenchId, Box<CaseWitness>)>,
    qualified: Option<Qualification>,
    saved: Option<(IndexId, WorkbenchId, WorkbenchId)>,
    runs: Vec<RunChoice>,
    body: String,
    detail: String,
    full_output: Option<(WorkbenchId, String)>,
}

struct RunChoice {
    index: IndexId,
    id: WorkbenchId,
    build: String,
    fixture: String,
}

struct Qualification {
    case: CaseSelection,
    binding: SearchBinding,
    literals: [String; 2],
}

impl CaseReview {
    pub(super) fn remember_run(&mut self, index: IndexId, run: WorkbenchId, witness: &CaseWitness) {
        if !self
            .runs
            .iter()
            .any(|row| (row.index, row.id) == (index, run))
        {
            self.runs.push(RunChoice {
                index,
                id: run,
                build: witness.build.relative_path.clone(),
                fixture: witness.fixture.source_relative_path.clone(),
            });
        }
    }

    pub(super) fn run_choices(&self) -> String {
        if self.runs.is_empty() {
            return "No witnessed runs are available in this session. Return to the run that produced the evidence, or open a saved case decision from Records.".into();
        }
        let mut body = "Witnessed QA runs\nEnter /case open followed by the run number.".to_owned();
        for (i, row) in self.runs.iter().enumerate() {
            let _ = write!(
                body,
                "\n{}. Build: {} · Fixture: {}",
                i + 1,
                row.build,
                row.fixture
            );
        }
        body
    }

    pub(super) fn qualified_view(&self) -> Option<(&str, &[String; 2])> {
        self.qualified
            .as_ref()
            .map(|q| (self.body.as_str(), &q.literals))
    }

    fn describe_output(&mut self, run: WorkbenchId, locator: &str, exit_code: u32) {
        let filename = locator
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !matches!(*name, "" | "." | ".."))
            .unwrap_or(locator);
        self.detail = format!("Output inspected\nFile: {filename}\nExit code: {exit_code}");
        self.full_output = Some((run, locator.to_owned()));
    }

    pub(super) fn full_result<'a>(&self, overview: &'a str) -> Cow<'a, str> {
        match &self.full_output {
            Some((run, locator)) => Cow::Owned(format!(
                "{overview}\n\nRun ID: {run}\nFull output locator: {locator}"
            )),
            None => Cow::Borrowed(overview),
        }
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

pub(super) fn retention_summary(retention: airk_core::workbench_records::Retention) -> String {
    use airk_core::workbench_records::RetentionMode;
    let mode = match retention.mode {
        RetentionMode::Days90 => "90 days",
        RetentionMode::UntilRemoved => "Until removed",
    };
    match retention.expires_at_ms {
        Some(millis) => match time::OffsetDateTime::from_unix_timestamp((millis / 1_000) as i64) {
            Ok(expiry) => format!("Retention: {mode}\nExpires: {} (UTC)", expiry.date()),
            Err(_) => format!("Retention: {mode}\nExpiry date unavailable"),
        },
        None => format!("Retention: {mode}"),
    }
}

impl Chat {
    pub(super) fn reopen_address(
        &self,
        argument: &str,
        class: WorkReadClass,
        wrong_class: &str,
    ) -> Result<(IndexId, WorkbenchId), ErrorLine> {
        if argument.contains(' ') {
            return address(argument);
        }
        let (index, record) = self.record_choice(argument)?;
        if record.class != class {
            return Err(input(wrong_class));
        }
        self.scope.live_read_grant()?;
        Ok((index, record.id))
    }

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
            "open" if arg.is_empty() => {
                self.scope.live_read_grant()?;
                if let Some((index, id, evidence)) = self.cases.saved
                    && let Row::CaseRunDetail {
                        run_id, receipt, ..
                    } = self.disposition(
                        index,
                        id,
                        Action::ReadCaseDetail {
                            record_id: evidence,
                        },
                    )?
                    && receipt.project_id == self.project.id
                    && receipt.validate(run_id, index).is_ok()
                {
                    self.cases.remember_run(index, run_id, &receipt);
                }
                let choices = self.cases.run_choices();
                self.cases.body.clone_from(&choices);
                self.cases.detail.clear();
                return super::console_write(writeln!(
                    cx.io.stderr,
                    "{}",
                    super::safe(&choices, true)
                ));
            }
            "open" => {
                let (index, run_id) = if arg.contains(' ') {
                    address(arg)?
                } else {
                    let row = arg
                        .parse::<usize>()
                        .ok()
                        .and_then(|n| n.checked_sub(1))
                        .and_then(|i| self.cases.runs.get(i))
                        .ok_or_else(|| input("Enter /case open and choose a witnessed run."))?;
                    (row.index, row.id)
                };
                self.cases.opened = None;
                self.cases.qualified = None;
                let result = self.disposition(index, run_id, Action::ReadCaseRun { run_id })?;
                if let Row::CaseRunDetail {
                    run_id: observed,
                    receipt,
                    availability,
                    ..
                } = &result
                    && *observed == run_id
                    && receipt.project_id == self.project.id
                    && receipt.validate(run_id, index).is_ok()
                {
                    self.cases.remember_run(index, run_id, receipt);
                    if *availability == CaseAvailability::Qualified {
                        self.cases.opened = Some((index, run_id, receipt.clone()));
                    }
                }
                result
            }
            "check" => return self.qualify_case(cx, arg),
            "accept" => {
                let (id, by) = if let Some((id, by)) = arg.split_once(' ')
                    && let Ok(id) = id.parse::<WorkbenchId>()
                {
                    (id, by)
                } else {
                    let id = id()?
                        .try_into()
                        .map_err(|_| input("Could not prepare the acceptance."))?;
                    (id, arg)
                };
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
                let (index, id) = self.reopen_address(
                    arg,
                    WorkReadClass::Decision,
                    "That row is not a case decision. Choose a number labeled Decision on the current Records page.",
                )?;
                self.cases.opened = None;
                self.cases.qualified = None;
                self.cases.saved = None;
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
                let detail = self.disposition(
                    index,
                    id,
                    Action::ReadCaseDetail {
                        record_id: if action == "note" { id } else { evidence },
                    },
                )?;
                if let Row::CaseRunDetail {
                    run_id, receipt, ..
                } = &detail
                    && receipt.project_id == self.project.id
                    && receipt.validate(*run_id, index).is_ok()
                {
                    self.cases.remember_run(index, *run_id, receipt);
                }
                detail
            }
            _ => {
                return Err(input(
                    "Use /case open, check, accept, reopen, note or receipt.",
                ));
            }
        };
        self.cases.detail.clear();
        self.cases.full_output = None;
        self.cases.body = match &result {
            Row::CaseRunDetail {
                run_id,
                receipt,
                availability,
                ..
            } => {
                self.cases
                    .describe_output(*run_id, &receipt.output.locator, receipt.exit_code);
                format!(
                    "Witnessed run\nBuild: {}\nFixture: {}\nFormat: Manuscript DOCX\n{}",
                    receipt.build.relative_path,
                    receipt.fixture.source_relative_path,
                    availability_label(availability)
                )
            }
            Row::CaseFound { .. } => {
                self.cases.detail = "Use /case note to show the saved note.".into();
                decision_summary(&result)
            }
            Row::CaseAccepted { .. } => decision_summary(&result),
            Row::NoteDetail { text, .. } => format!("Saved note\n{text}"),
            other => result_message(other),
        };
        if let Some(notice) = fixture_notice(&result) {
            self.cases.body.push_str("\nWitnessed fixture · ");
            self.cases.body.push_str(notice);
        }
        let summary = self.cases.panel().summary();
        show_value(cx, &mut self.retained_result, &result, &summary)
    }

    fn qualify_case(&mut self, cx: &mut Context, arg: &str) -> Result<(), ErrorLine> {
        self.cases.qualified = None;
        self.cases.detail.clear();
        self.cases.full_output = None;
        let (index, run, witness) = self
            .cases
            .opened
            .as_ref()
            .ok_or_else(|| input("Open the witnessed run first."))?;
        let (index, run) = (*index, *run);
        let usage = || {
            input("Enter /case check with expected present text, then | and expected absent text.")
        };
        let mut parts = arg.splitn(3, '|').map(str::trim);
        let first = parts
            .next()
            .filter(|text| !text.is_empty())
            .ok_or_else(usage)?;
        let second = parts
            .next()
            .filter(|text| !text.is_empty())
            .ok_or_else(usage)?;
        let binding = self.scope.search_binding()?;
        let mut build = witness.build.clone();
        let mut fixture = witness.fixture.clone();
        let (present, absent) = if let Some(third) = parts.next() {
            // Keep existing exact syntax callable for previously scripted console sessions.
            let mut ids = first.split_whitespace();
            let number = ids
                .next()
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
                .ok_or_else(usage)?;
            let Some(EvidenceOrigin::Source(source)) = self
                .draft
                .evidence
                .get(number)
                .filter(|item| !item.removed)
                .map(|item| &item.origin)
            else {
                return Err(input(
                    "Select indexed fixture evidence for the witnessed run.",
                ));
            };
            if !binding.in_scope(source) || source.index_id != index {
                return Err(input(
                    "Select fixture evidence from the owning index in this project.",
                ));
            }
            fixture.source_root_id = source.source_root_id;
            fixture
                .source_relative_path
                .clone_from(&source.source_relative_path);
            fixture.lines = None;
            if let Some(hash) = ids.next() {
                build.artifact_sha256 = hash.parse().map_err(|_| usage())?;
                fixture.content_sha256 =
                    Some(ids.next().ok_or_else(usage)?.parse().map_err(|_| usage())?);
            }
            if ids.next().is_some() {
                return Err(usage());
            }
            (second, third)
        } else {
            (first, second)
        };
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
            fixture,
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
        let retained = if let Row::CaseQualified {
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
                "Build: {}\nFixture: {}\nFormat: Manuscript DOCX",
                case.build.relative_path, case.fixture.source_relative_path
            );
            let locator = witness.output.locator.clone();
            let exit_code = witness.exit_code;
            let retained = serde_json::json!({"result": &result, "receipt": witness});
            self.cases.describe_output(*run_id, &locator, exit_code);
            self.cases
                .detail
                .push_str("\nScope: this build, fixture and format");
            self.cases.qualified = Some(Qualification {
                case,
                binding,
                literals: [present.into(), absent.into()],
            });
            Some(retained)
        } else {
            self.cases.body = result_message(&result);
            None
        };
        if let Some(notice) = fixture_notice(&result) {
            self.cases.body.push_str("\nWitnessed fixture · ");
            self.cases.body.push_str(notice);
        }
        let summary = self.cases.panel().summary();
        show_value(cx, &mut self.retained_result, &result, &summary)?;
        if retained.is_some() {
            self.retained_result = retained;
        }
        Ok(())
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
pub(super) fn decision_summary(row: &Row) -> String {
    match row {
        Row::CaseFound {
            recorded_by,
            retention,
            availability,
            ..
        } => {
            let evidence = match availability {
                CaseAvailability::Qualified => {
                    "Recorded run evidence is available. Use /case receipt to read it.".into()
                }
                other => availability_label(other),
            };
            format!(
                "Saved case decision\nRecorded by {recorded_by}\n{}\n{evidence}",
                retention_summary(*retention)
            )
        }
        Row::CaseAccepted { retention, .. } => format!(
            "Case accepted\nDecision saved\n{}",
            retention_summary(*retention)
        ),
        Row::CaseQualified { .. } => {
            "The witnessed run meets the case checks. Review it with /case before accepting.".into()
        }
        Row::CaseRunDetail {
            receipt,
            availability,
            ..
        } => format!(
            "Witnessed run\nBuild: {}\nFixture: {}\n{}",
            receipt.build.relative_path,
            receipt.fixture.source_relative_path,
            availability_label(availability)
        ),
        _ => result_message(row),
    }
}

fn result_message(row: &Row) -> String {
    match row {
        Row::CaseUnavailable { reason } => crate::cli::case::detail(*reason).into(),
        Row::Missing => "Saved case missing".into(),
        Row::Expired => "Saved case expired".into(),
        Row::RecordingOff => "Recording off · No decision saved".into(),
        _ => "Export the result to inspect the complete case receipt.".into(),
    }
}

#[cfg(test)]
#[test]
fn case_overview_shows_the_filename_and_full_result_keeps_the_locator() {
    let mut review = CaseReview::default();
    let run = "0123456789abcdef0123456789abcdef".parse().unwrap();
    for locator in [
        r"case-outputs\release/check.docx",
        r"case-outputs/release\check.docx",
    ] {
        review.describe_output(run, locator, 0);
        let overview = review.panel().summary();
        assert!(overview.contains("Output inspected\nFile: check.docx\nExit code: 0"));
        assert!(!overview.contains("case-outputs"));
        assert!(!overview.contains("01234567"));
        let full = review.full_result(&overview);
        assert!(full.contains("Run ID: 0123456789abcdef0123456789abcdef"));
        assert!(full.ends_with(locator));
    }

    review.describe_output(run, "case-outputs/", 0);
    assert!(review.panel().summary().contains("File: case-outputs/"));
}

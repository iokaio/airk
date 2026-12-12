// SPDX-License-Identifier: Apache-2.0
//! The case record operations use the same live project gate as dispositions.
use crate::{
    service_runtime::case_receipts::{Qualification, read_run},
    workbench_records::{Lookup, RecordRepository, RecordScope, WriteResult},
};
use airk_core::workbench_records::{
    CaseAvailability, CaseRefusal, CaseSelection, CaseWitness, DispositionAction,
    ProjectDispositionOutcome as Outcome, ProjectDispositionRequest, RecordBody, WorkbenchId,
};
use anyhow::Result;

pub(super) fn run(
    repo: &RecordRepository,
    owner: &RecordScope,
    request: ProjectDispositionRequest,
    context: &Qualification<'_>,
) -> Result<Outcome> {
    if !cfg!(windows) {
        return Ok(unavailable(CaseRefusal::CustodyUnavailable));
    }
    let outcome = match request.request {
        DispositionAction::QualifyCase { run_id, case } => {
            match qualified(repo, owner, context, run_id, &case) {
                Ok((receipt, held)) => Outcome::CaseQualified {
                    run_id,
                    case_id: receipt.case_id,
                    fixture_status: held.fixture_warning(),
                },
                Err(refusal) => unavailable(refusal),
            }
        }
        DispositionAction::AcceptCase {
            run_id,
            case,
            author,
            text,
        } => {
            let (receipt, held) = match qualified(repo, owner, context, run_id, &case) {
                Ok(qualified) => qualified,
                Err(refusal) => return Ok(unavailable(refusal)),
            };
            match repo.save_case_decision(owner, request.id, run_id, &receipt, author, text)? {
                WriteResult::Accepted((saved, evidence)) => Outcome::CaseAccepted {
                    id: saved.id,
                    run_id,
                    case_id: receipt.case_id,
                    saved_at_ms: saved.saved_at_ms,
                    retention: saved.retention,
                    evidence,
                    fixture_status: held.fixture_warning(),
                },
                WriteResult::RecordingOff => Outcome::RecordingOff,
            }
        }
        DispositionAction::ReadCaseRun { run_id } => match read_run(repo, owner, run_id) {
            Ok((_, witness)) => detail(context, run_id, witness),
            Err(reason) => unavailable(reason),
        },
        action @ (DispositionAction::ReopenCase | DispositionAction::ReadCaseDetail { .. }) => {
            let stored = match repo.reopen_case_decision(owner, request.id)? {
                Lookup::Found(stored) => stored,
                Lookup::Missing => return Ok(Outcome::Missing),
                Lookup::Expired => return Ok(Outcome::Expired),
            };
            let RecordBody::Decision {
                decided_by, text, ..
            } = stored.decision.body
            else {
                unreachable!("case reopen accepted a non-Decision row");
            };
            match action {
                DispositionAction::ReadCaseDetail { record_id } if record_id == request.id => {
                    Outcome::NoteDetail {
                        id: record_id,
                        text,
                    }
                }
                DispositionAction::ReadCaseDetail { record_id }
                    if record_id == stored.evidence_id =>
                {
                    match stored.evidence {
                        Ok((run, witness)) => detail(context, run, witness),
                        Err(reason) => unavailable(reason),
                    }
                }
                DispositionAction::ReadCaseDetail { .. } => unavailable(CaseRefusal::OutOfScope),
                _ => {
                    let availability = stored.evidence.and_then(|(run, witness)| {
                        context.check(run, &witness, &witness.selection())
                    });
                    let fixture_status = availability
                        .as_ref()
                        .ok()
                        .and_then(|case| case.fixture_warning());
                    Outcome::CaseFound {
                        id: stored.decision.id,
                        recorded_by: decided_by,
                        saved_at_ms: stored.decision.saved_at_ms,
                        retention: stored.decision.retention,
                        evidence_id: stored.evidence_id,
                        availability: CaseAvailability::from(availability.map(drop)),
                        fixture_status,
                    }
                }
            }
        }
        DispositionAction::Save { .. }
        | DispositionAction::Reopen
        | DispositionAction::ReadDetail { .. } => {
            unreachable!("case route received a non-case disposition")
        }
    };
    Ok(outcome)
}

fn qualified(
    repo: &RecordRepository,
    owner: &RecordScope,
    context: &Qualification<'_>,
    run: WorkbenchId,
    case: &CaseSelection,
) -> Result<
    (
        CaseWitness,
        crate::service_runtime::case_receipts::QualifiedCase,
    ),
    CaseRefusal,
> {
    context.admit(case)?;
    let (_, receipt) = read_run(repo, owner, run)?;
    let held = context.check(run, &receipt, case)?;
    Ok((receipt, held))
}

fn detail(context: &Qualification<'_>, run_id: WorkbenchId, witness: CaseWitness) -> Outcome {
    let availability = context.check(run_id, &witness, &witness.selection());
    if matches!(
        availability,
        Err(CaseRefusal::OutOfScope | CaseRefusal::CustodyUnavailable)
    ) {
        return unavailable(availability.err().expect("detail unavailable"));
    }
    let fixture_status = availability
        .as_ref()
        .ok()
        .and_then(|case| case.fixture_warning());
    Outcome::CaseRunDetail {
        run_id,
        receipt: Box::new(witness),
        availability: CaseAvailability::from(availability.map(drop)),
        fixture_status,
    }
}

fn unavailable(reason: CaseRefusal) -> Outcome {
    Outcome::CaseUnavailable { reason }
}

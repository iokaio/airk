// SPDX-License-Identifier: Apache-2.0
//! Change report provenance in the admitted native repository.

use super::*;
use airk_core::workbench_records::{
    AssertionOutcome, Status, Witness, transfer::WitnessVerification,
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ReopenedChangeReport {
    pub report: WorkRecord,
    /// Same order as the report's questions, statements and references.
    pub references: Vec<ReportLink>,
}

#[derive(Debug, Serialize)]
pub struct ReportLink {
    pub status: LinkStatus,
    pub witnesses: Vec<ReportWitness>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkStatus {
    Found,
    Missing,
    Expired,
    Removed,
}

#[derive(Debug, Serialize)]
pub struct ReportWitness {
    pub id: WorkbenchId,
    pub status: Status,
    pub witness: Witness,
    pub observed_termination: Option<airk_core::agent_assist::receipt::Termination>,
    pub reported_output: Option<AssertionOutcome>,
    pub witness_verification: WitnessVerification,
}

pub(super) fn summarize_witness(
    row: &TrailEvent,
    verification: WitnessVerification,
) -> ReportWitness {
    witness_facts(
        row.id,
        airk_core::workbench_records::transfer::WitnessFacts::from_event(row),
        verification,
    )
}

pub(super) fn witness_facts(
    id: WorkbenchId,
    facts: airk_core::workbench_records::transfer::WitnessFacts,
    verification: WitnessVerification,
) -> ReportWitness {
    ReportWitness {
        id,
        status: facts.status,
        witness: facts.witness,
        observed_termination: facts.termination,
        reported_output: facts.output,
        witness_verification: verification,
    }
}

fn verify_scope(scope: &RecordScope, row: &WorkRecord) -> Result<()> {
    scope.record_body(row.index_id, &row.body)
}

fn admitted_link(
    db: &Connection,
    scope: &RecordScope,
    reference: &RecordReference,
) -> Result<Option<WorkRecord>> {
    if let Some(locator) = &reference.locator {
        scope.locator(locator)?;
    }
    let Some(row) = rows::record(db, scope.index, reference.id)? else {
        return Ok(None);
    };
    if row.body.class() != reference.class || verify_scope(scope, &row).is_err() {
        return Ok(None);
    }
    if let Some(locator) = &reference.locator
        && !matches!(&row.body, RecordBody::SelectedEvidence { source, .. } if source == locator)
    {
        return Ok(None);
    }
    Ok(Some(row))
}

pub(super) fn admit(
    db: &Connection,
    scope: &RecordScope,
    body: &RecordBody,
    now: u64,
) -> Result<()> {
    for reference in body.references() {
        let row =
            admitted_link(db, scope, reference)?.context("change report reference unavailable")?;
        ensure!(
            !row.retention.expired_at(now),
            "change report reference expired"
        );
    }
    Ok(())
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn reopen_report(
        &self,
        scope: &RecordScope,
        id: WorkbenchId,
    ) -> Result<Lookup<ReopenedChangeReport>> {
        self.read_snapshot(|snapshot| {
            let Some(db) = snapshot.db else {
                return Ok(Lookup::Missing);
            };
            let Some(row) = rows::record(db, scope.index, id)? else {
                return Ok(Lookup::Missing);
            };
            if row.body.class() != RecordClass::ChangeReport || verify_scope(scope, &row).is_err() {
                return Ok(Lookup::Missing);
            }
            if row.retention.expired_at(snapshot.now_ms) {
                return Ok(Lookup::Expired);
            }
            let references = row
                .body
                .references()
                .into_iter()
                .map(|reference| {
                    let (status, witnesses) = match admitted_link(db, scope, reference)? {
                        None => (LinkStatus::Missing, Vec::new()),
                        Some(target) if target.retention.expired_at(snapshot.now_ms) => {
                            (LinkStatus::Expired, Vec::new())
                        }
                        Some(target) => {
                            let mut witnesses = Vec::new();
                            for reference in target.body.witnesses() {
                                if let Some(event) =
                                    rows::project_event(db, scope.index, reference.event_id)?
                                    && !event.retention.expired_at(snapshot.now_ms)
                                    && event
                                        .event
                                        .locator()
                                        .is_none_or(|loc| scope.locator(loc).is_ok())
                                {
                                    witnesses.push(summarize_witness(
                                        &event,
                                        WitnessVerification::LocalAdmitted,
                                    ));
                                }
                            }
                            (LinkStatus::Found, witnesses)
                        }
                    };
                    Ok(ReportLink { status, witnesses })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Lookup::Found(ReopenedChangeReport {
                report: row,
                references,
            }))
        })
    }
}

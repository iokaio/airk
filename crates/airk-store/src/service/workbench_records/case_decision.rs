// SPDX-License-Identifier: Apache-2.0
//! Atomic linking and snapshot reopen for cases using the existing record format.
use super::*;
use airk_core::workbench_records::{
    Authority, CaseWitness, ExcerptState, Observation, WitnessReference, case_evidence_id,
};

pub struct CaseDecision {
    pub decision: WorkRecord,
    pub evidence_id: WorkbenchId,
    pub evidence: Option<(WorkbenchId, CaseWitness)>,
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn save_case_decision(
        &self,
        scope: &RecordScope,
        decision_id: WorkbenchId,
        run_id: WorkbenchId,
        witnessed: &CaseWitness,
        author: String,
        text: String,
    ) -> Result<WriteResult<(RecordReceipt, RecordReference)>> {
        self.write(|db, now| {
            let settings = self.admission.record_settings();
            let decision_policy = effective_policy(db, RecordClass::Decision, settings)?;
            let evidence_policy = effective_policy(db, RecordClass::SelectedEvidence, settings)?;
            if !decision_policy.enabled || !evidence_policy.enabled {
                return Ok(WriteResult::RecordingOff);
            }
            let Lookup::Found(event) = lookup(rows::event(db, scope.index, run_id)?, now) else {
                bail!("case witness disappeared before save");
            };
            ensure!(
                matches!(&event.event, Observation::CaseWitness(receipt) if receipt.as_ref() == witnessed),
                "case witness changed before save",
            );
            let evidence_id = case_evidence_id(scope.index, decision_id, run_id)?;
            let locator = witnessed.fixture.clone();
            let reference = RecordReference {
                class: RecordClass::SelectedEvidence,
                id: evidence_id,
                locator: Some(locator.clone()),
            };
            let evidence = RecordDraft {
                id: evidence_id,
                index_id: scope.index,
                body: RecordBody::SelectedEvidence {
                    source: locator,
                    excerpt: None,
                    excerpt_state: ExcerptState::LocationOnly,
                    witnesses: vec![WitnessReference { event_id: run_id }],
                },
            };
            let decision = RecordDraft {
                id: decision_id,
                index_id: scope.index,
                body: RecordBody::Decision {
                    text,
                    decided_by: author,
                    authority: Authority::Unverified,
                    scope: format!("case:{}", witnessed.case_id),
                    corrects: None,
                    references: vec![reference.clone()],
                },
            };
            let linked = save_one(db, scope, evidence, evidence_policy, now)?;
            let record = save_one(db, scope, decision, decision_policy, now)?;
            ensure!(
                !linked.retention.expired_at(now) && !record.retention.expired_at(now),
                "case acceptance record expired",
            );
            Ok(WriteResult::Accepted(((&record).into(), reference)))
        })
    }

    pub fn reopen_case_decision(
        &self,
        scope: &RecordScope,
        id: WorkbenchId,
    ) -> Result<Lookup<CaseDecision>> {
        self.read_snapshot(|snapshot| {
            let Some(db) = snapshot.db else {
                return Ok(Lookup::Missing);
            };
            let decision = match lookup(rows::record(db, scope.index, id)?, snapshot.now_ms) {
                Lookup::Missing => return Ok(Lookup::Missing),
                Lookup::Expired => return Ok(Lookup::Expired),
                Lookup::Found(decision) => decision,
            };
            let RecordBody::Decision {
                scope: claimed,
                references,
                ..
            } = &decision.body
            else {
                return Ok(Lookup::Missing);
            };
            let [link] = references.as_slice() else {
                return Ok(Lookup::Missing);
            };
            if !claimed.starts_with("case:") || link.class != RecordClass::SelectedEvidence {
                return Ok(Lookup::Missing);
            }
            let evidence = (|| -> Result<_> {
                let Lookup::Found(row) =
                    lookup(rows::record(db, scope.index, link.id)?, snapshot.now_ms)
                else {
                    return Ok(None);
                };
                let RecordBody::SelectedEvidence {
                    source,
                    excerpt: None,
                    excerpt_state: ExcerptState::LocationOnly,
                    witnesses,
                } = row.body
                else {
                    return Ok(None);
                };
                let [WitnessReference { event_id }] = witnesses.as_slice() else {
                    return Ok(None);
                };
                if link.locator.as_ref() != Some(&source)
                    || case_evidence_id(scope.index, id, *event_id)? != link.id
                {
                    return Ok(None);
                }
                let Lookup::Found(event) =
                    lookup(rows::event(db, scope.index, *event_id)?, snapshot.now_ms)
                else {
                    return Ok(None);
                };
                let Observation::CaseWitness(witness) = event.event else {
                    return Ok(None);
                };
                if witness.fixture != source || *claimed != format!("case:{}", witness.case_id) {
                    return Ok(None);
                }
                Ok(Some((*event_id, *witness)))
            })()?;
            Ok(Lookup::Found(CaseDecision {
                evidence_id: link.id,
                decision,
                evidence,
            }))
        })
    }
}

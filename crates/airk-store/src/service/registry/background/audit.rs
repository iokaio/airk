// SPDX-License-Identifier: Apache-2.0
//! Bounded integrity-maintenance state inside the existing service registry.
//! Rows and dated observations confer no query or repair authority.
use super::super::{ServiceRegistry, jobs};
use crate::service::{
    ProjectLease,
    collection::integrity::verify::{RetainedAuditCompletionProof, RetainedAuditObservation},
};
use airk_core::service::{JobKind, JobState, ProjectBinding};
use anyhow::{Result, ensure};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
pub(crate) mod automatic;
pub use automatic::{
    APPLY_SUSPEND_MS, AutomaticAuditContext, AutomaticAuditPreempt, REVIEW_AUDIT_SUSPEND_MS,
    YieldAuditObservation,
};
const MAX_STATE: usize = 4096;
impl ServiceRegistry {
    /// Record actual retained-data coverage while the same fenced Verify still
    /// owns its live drain evidence. This observation cannot clear an audit veto,
    /// mark whole optional coverage complete or authorize private fast readers.
    pub fn record_retained_audit(
        &mut self,
        lease: &ProjectLease,
        proof: &RetainedAuditCompletionProof,
    ) -> Result<()> {
        let observation = proof.observation();
        observation.validate()?;
        let bytes = serde_json::to_vec(observation)?;
        ensure!(
            bytes.len() <= MAX_STATE,
            "retained audit observation exceeds bound"
        );
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let epoch = jobs::worker_epoch(&tx, &self.root, lease)?;
        // The opaque proof selects its own exact admitted job; no caller flag or
        // serialized coverage record can substitute for physical evidence.
        let job = proof.job();
        let record = jobs::record(&tx, job)?;
        ensure!(
            record.project == lease.identity().0
                && matches!(record.kind, JobKind::Verify | JobKind::Repair)
                && record.state == JobState::Running
                && record.fencing_generation == epoch
                && proof.matches(&tx, &record)?,
            "foreign retained audit observation"
        );
        super::super::integrity_guard::require_no_owner_damage(
            &tx,
            record.project,
            observation.head.incarnation,
        )?;
        tx.execute("INSERT OR IGNORE INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms) VALUES(?1,0,0,NULL,0,0,NULL,NULL,NULL,0)", [record.project.to_string()])?;
        let changed = tx.execute("UPDATE service_background_audit SET revision=revision+1,coverage=?1 WHERE project=?2 AND coverage IS NOT ?1 AND revision<9223372036854775807", params![bytes, record.project.to_string()])?;
        if changed == 0 {
            let equal: bool = tx.query_row(
                "SELECT coverage IS ?1 FROM service_background_audit WHERE project=?2",
                params![bytes, record.project.to_string()],
                |row| row.get(0),
            )?;
            ensure!(equal, "background audit revision exhausted");
        }
        tx.commit()?;
        Ok(())
    }
    pub fn retained_audit_observation(
        &self,
        project: ProjectBinding,
    ) -> Result<Option<RetainedAuditObservation>> {
        let bytes: Option<Option<Vec<u8>>> = self
            .connection
            .query_row(
                "SELECT substr(coverage,1,4097) FROM service_background_audit WHERE project=?1",
                [project.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        bytes
            .flatten()
            .map(|bytes| {
                ensure!(
                    bytes.len() <= MAX_STATE,
                    "retained audit observation exceeds bound"
                );
                let observation: RetainedAuditObservation = serde_json::from_slice(&bytes)?;
                observation.validate()?;
                Ok(observation)
            })
            .transpose()
    }
}

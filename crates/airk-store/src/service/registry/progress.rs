// SPDX-License-Identifier: Apache-2.0
//! Fenced bounded work snapshots. Reads use ledger metadata, never collection state.
use super::ServiceRegistry;
use airk_core::{
    service::{JobKind, JobState, ProjectBinding, WorkerIdentity},
    service_progress::{
        JobWork, ProgressObservation, ProgressUnit, WorkActivity, WorkPhase, WorkProgress,
    },
};

/// Shared native conversion of `(work, kind, progress)` into `(count, same_unit_total, unit)`
/// (Decision 196 / S5). Totals are emitted only when they have the exact same unit as `count`.
pub(super) fn progress_count_and_unit(
    work: JobWork,
    kind: JobKind,
    progress: &WorkProgress,
) -> (u64, Option<u64>, Option<ProgressUnit>) {
    let exclusion = work == JobWork::ApplyingExclusion
        || progress.activity == Some(WorkActivity::ApplyingExclusion);
    match progress.phase {
        WorkPhase::Discovering => (
            progress.discovered_files.unwrap_or(0),
            None,
            Some(ProgressUnit::FilesFound),
        ),
        WorkPhase::Extracting => {
            let processed = progress
                .captured_files
                .max(progress.indexed_files.unwrap_or(0));
            let total = progress.total_files.filter(|t| *t > 0 && processed <= *t);
            (processed, total, Some(ProgressUnit::FilesRead))
        }
        WorkPhase::Preparing if exclusion => {
            let processed = progress.prepared_changes;
            let total = progress.total_files.filter(|t| *t > 0 && processed <= *t);
            (processed, total, Some(ProgressUnit::ExcludedFilesRemoved))
        }
        WorkPhase::Preparing => (
            progress.prepared_changes,
            None,
            Some(ProgressUnit::ChangesPrepared),
        ),
        WorkPhase::Publishing if exclusion => {
            let processed = progress.committed_changes;
            let total = progress.total_files.filter(|t| *t > 0 && processed <= *t);
            (processed, total, Some(ProgressUnit::ExcludedFilesRemoved))
        }
        WorkPhase::Publishing => {
            let processed = progress.committed_changes;
            let total = (progress.prepared_changes > 0 && processed <= progress.prepared_changes)
                .then_some(progress.prepared_changes);
            (processed, total, Some(ProgressUnit::ChangesCommitted))
        }
        WorkPhase::Retiring if exclusion => (
            progress.verified_objects,
            None,
            Some(ProgressUnit::ObjectsChecked),
        ),
        WorkPhase::Retiring => (
            progress.verified_objects,
            None,
            Some(ProgressUnit::ObjectsReclaimed),
        ),
        WorkPhase::Verifying => {
            let processed = progress.verified_objects;
            let total = if matches!(kind, JobKind::Inspect | JobKind::PlanInspect) {
                None
            } else {
                progress.total_files.filter(|t| *t > 0 && processed <= *t)
            };
            (processed, total, Some(ProgressUnit::ObjectsChecked))
        }
        WorkPhase::Embedding => (progress.completed_semantic_units.unwrap_or(0), None, None),
        WorkPhase::Starting | WorkPhase::Recovering | WorkPhase::Finished => {
            if work == JobWork::Indexing
                && let Some(indexed) = progress.indexed_files
            {
                let total = progress.total_files.filter(|t| *t > 0 && indexed <= *t);
                (indexed, total, Some(ProgressUnit::FilesRead))
            } else {
                (0, None, None)
            }
        }
    }
}
use anyhow::{Result, ensure};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
#[cfg(test)]
mod tests;

impl ServiceRegistry {
    /// The fenced owner or its private supervisor records these observations.
    /// The supervisor first matches the reply to its current resource grant.
    pub fn observe_progress(
        &mut self,
        identity: WorkerIdentity,
        progress: &WorkProgress,
        now_ms: u64,
    ) -> Result<()> {
        progress.validate()?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let job = super::jobs::record(&tx, progress.job)?;
        let epoch: i64 = tx.query_row(
            "SELECT epoch FROM projects WHERE binding=?1",
            [identity.project.to_string()],
            |row| row.get(0),
        )?;
        ensure!(
            job.project == identity.project
                && job.fencing_generation == identity.fencing_generation
                && u64::try_from(epoch)? == identity.fencing_generation
                && job.state != JobState::Pending,
            "foreign or stale work observation"
        );
        let prior: Option<Vec<u8>> = tx
            .query_row(
                "SELECT substr(observation,1,4097) FROM service_progress WHERE project=?1",
                [identity.project.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(prior) = prior {
            ensure!(prior.len() <= 4096, "oversized cached work observation");
            let prior: ProgressObservation = serde_json::from_slice(&prior)?;
            if prior.progress.job == progress.job
                && prior.worker == identity
                && prior.progress.grant == progress.grant
            {
                ensure!(
                    progress.sequence >= prior.progress.sequence
                        && progress.elapsed_ms >= prior.progress.elapsed_ms
                        && progress.captured_files >= prior.progress.captured_files
                        && progress.extracted_files >= prior.progress.extracted_files
                        && progress.prepared_changes >= prior.progress.prepared_changes
                        && progress.committed_changes >= prior.progress.committed_changes
                        && progress.publications >= prior.progress.publications
                        && progress.verified_objects >= prior.progress.verified_objects
                        && (!prior.progress.stalled || progress.stalled),
                    "out of order work observation"
                );
            } else if prior.progress.job == progress.job {
                ensure!(
                    identity.fencing_generation > prior.worker.fencing_generation,
                    "old grant cannot replace current progress"
                );
            } else {
                let newer:bool=tx.query_row("SELECT a.seq>b.seq OR a.epoch>b.epoch FROM service_jobs a JOIN service_jobs b ON b.id=?1 WHERE a.id=?2",params![prior.progress.job.to_string(),progress.job.to_string()],|row|row.get(0))?;
                ensure!(newer, "old job cannot replace newer progress");
            }
        }
        let mut persisted_progress = progress.clone();
        persisted_progress.work = None;
        persisted_progress.unit = None;
        persisted_progress.can_stop = None;
        persisted_progress.retry = None;
        let mut persisted_job = job;
        persisted_job.work = None;
        persisted_job.can_stop = None;
        persisted_job.retry = None;
        let observation = ProgressObservation {
            worker: identity,
            current_fencing_generation: identity.fencing_generation,
            progress: persisted_progress,
            observed_unix_ms: now_ms,
            job: persisted_job,
        };
        let bytes = serde_json::to_vec(&observation)?;
        ensure!(bytes.len() <= 4096, "work observation exceeds byte budget");
        tx.execute("INSERT INTO service_progress VALUES(?1,?2,?3) ON CONFLICT(project) DO UPDATE SET job=excluded.job,observation=excluded.observation",params![identity.project.to_string(),progress.job.to_string(),bytes])?;
        super::maintenance::record_progress(&tx, &observation)?;
        tx.commit()?;
        Ok(())
    }
    pub fn progress_observation(
        &self,
        project: ProjectBinding,
    ) -> Result<Option<ProgressObservation>> {
        let registered = self.get(project)?;
        let bytes: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT substr(observation,1,4097) FROM service_progress WHERE project=?1",
                [project.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(bytes) = bytes else {
            return Ok(None);
        };
        ensure!(bytes.len() <= 4096, "oversized work observation");
        let mut observation: ProgressObservation = serde_json::from_slice(&bytes)?;
        observation.current_fencing_generation = registered.fencing_generation;
        observation.progress.validate()?;
        let current_job = self.job(observation.progress.job)?;
        ensure!(
            observation.worker.project == project && current_job.project == project,
            "work observation binding changed"
        );
        // B3 / C4: Never lend a saved progress sample from an earlier worker
        // generation or from a prior running attempt to a Pending or re-claimed
        // current job.
        if current_job.state == JobState::Pending
            || observation.worker.fencing_generation != current_job.fencing_generation
            || (current_job.state == JobState::Running
                && observation.worker.fencing_generation != registered.fencing_generation)
        {
            return Ok(None);
        }
        observation.job = current_job;
        if let Some(work) = observation.job.work {
            let (_, _, unit) =
                progress_count_and_unit(work, observation.job.kind, &observation.progress);
            observation.progress.work = Some(work);
            observation.progress.unit = unit;
            observation.progress.can_stop = observation.job.can_stop;
            observation.progress.retry = observation.job.retry;
        }
        Ok(Some(observation))
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Content-free work observations. Liveness is deliberately not work advancement.
pub use crate::service_records::{JobRetry, JobWork};
use crate::{
    identity::{Incarnation, RevisionToken, Sha256Digest},
    service_records::{JobRecord, WorkerIdentity},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkPhase {
    Starting,
    Discovering,
    Extracting,
    Preparing,
    Publishing,
    Embedding,
    Verifying,
    Recovering,
    Retiring,
    Finished,
}

/// Content-free activity label when `JobKind` and `WorkPhase` alone cannot
/// distinguish an operation (Decision 196).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkActivity {
    ApplyingExclusion,
}

/// Unit of a job's reported count (Decision 196). Totals are sent only in the
/// same unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProgressUnit {
    FilesFound,
    FilesRead,
    ChangesPrepared,
    ChangesCommitted,
    ExcludedFilesRemoved,
    ObjectsChecked,
    ObjectsReclaimed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkProgress {
    pub job: Sha256Digest,
    pub grant: Incarnation,
    pub sequence: u64,
    pub phase: WorkPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<WorkActivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<JobWork>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<ProgressUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_stop: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<JobRetry>,
    pub paused: bool,
    pub stalled: bool,
    pub elapsed_ms: u64,
    pub phase_elapsed_ms: u64,
    pub phase_totals_ms: std::collections::BTreeMap<WorkPhase, u64>,
    pub last_advance_age_ms: Option<u64>,
    /// Time without actual work advancement, excluding explicit project pause.
    pub unpaused_idle_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discovered_files: Option<u64>,
    pub captured_files: u64,
    pub extracted_files: u64,
    pub prepared_changes: u64,
    pub committed_changes: u64,
    pub publications: u64,
    pub verified_objects: u64,
    pub indexed_files: Option<u64>,
    pub total_files: Option<u64>,
    pub completed_semantic_units: Option<u64>,
    pub publication: Option<RevisionToken>,
}
impl WorkProgress {
    pub fn validate(&self) -> Result<()> {
        let phase_time = self
            .phase_totals_ms
            .values()
            .try_fold(0u64, |total, ms| total.checked_add(*ms))
            .context("service phase timing overflow")?;
        ensure!(
            self.phase_totals_ms.len() <= 11
                && phase_time <= self.elapsed_ms
                && self.phase_elapsed_ms <= self.elapsed_ms
                && self.unpaused_idle_ms <= self.elapsed_ms
                && self
                    .last_advance_age_ms
                    .is_none_or(|age| age <= self.elapsed_ms)
                && self.extracted_files <= self.captured_files
                && self.committed_changes <= self.prepared_changes,
            "incoherent service progress observation"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressObservation {
    pub worker: WorkerIdentity,
    pub current_fencing_generation: u64,
    pub progress: WorkProgress,
    pub observed_unix_ms: u64,
    pub job: JobRecord,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum ProgressSchema {
    #[serde(rename = "airk.service.progress/2")]
    V2,
}

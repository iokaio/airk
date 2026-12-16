// SPDX-License-Identifier: Apache-2.0
//! Owner-local vector progress shared by the supervisor and quick reads.
use airk_core::{identity::Incarnation, service::WorkerIdentity};
use std::sync::Mutex;

#[derive(Clone, Copy)]
struct LiveVectorSlot {
    worker: WorkerIdentity,
    grant: Incarnation,
    job: airk_core::identity::Sha256Digest,
    counts: Option<airk_core::service_progress::VectorFileCounts>,
}

/// One owner-local slot shared by the supervisor and that owner's quick reads.
/// Only registry-accepted reports for the active grant can populate it.
#[derive(Default)]
pub(super) struct LiveVectorProgress {
    slot: Mutex<Option<LiveVectorSlot>>,
}

impl LiveVectorProgress {
    pub(super) fn begin(&self, grant: &airk_core::service_resources::WorkAllowance) {
        *self
            .slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(LiveVectorSlot {
            worker: grant.identity,
            grant: grant.id,
            job: grant.job,
            counts: None,
        });
    }

    pub(super) fn record(
        &self,
        grant: &airk_core::service_resources::WorkAllowance,
        job: Option<&airk_core::service::JobRecord>,
        counts: Option<airk_core::service_progress::VectorFileCounts>,
    ) {
        let mut current = self
            .slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(slot) = current.as_mut() else {
            return;
        };
        if slot.grant != grant.id
            || slot.job != grant.job
            || slot.worker != grant.identity
            || job.is_some_and(|job| {
                job.id != slot.job
                    || job.project != slot.worker.project
                    || job.kind != airk_core::service::JobKind::Vectors
                    || job.state != airk_core::service::JobState::Running
                    || job.fencing_generation != slot.worker.fencing_generation
            })
        {
            return;
        }
        slot.counts = counts.filter(|counts| {
            job.is_some() && counts.vector_completed_files <= counts.vector_selected_files
        });
    }

    pub(super) fn finish(&self, grant: Incarnation) {
        let mut current = self
            .slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if current.is_some_and(|slot| slot.grant == grant) {
            *current = None;
        }
    }

    pub(super) fn clear(&self) {
        self.slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }

    pub(super) fn counts(
        &self,
        worker: WorkerIdentity,
        observation: Option<&airk_core::service_progress::ProgressObservation>,
    ) -> Option<airk_core::service_progress::VectorFileCounts> {
        let current = self.slot.try_lock().ok()?;
        let slot = current.as_ref()?;
        if slot.worker != worker {
            return None;
        }
        if let Some(observation) = observation
            && !(observation.worker == worker
                && observation.current_fencing_generation == worker.fencing_generation
                && observation.progress.grant == slot.grant
                && observation.progress.job == slot.job
                && observation.progress.validate().is_ok()
                && observation.job.id == slot.job
                && observation.job.project == worker.project
                && observation.job.kind == airk_core::service::JobKind::Vectors
                && observation.job.state == airk_core::service::JobState::Running
                && observation.job.fencing_generation == worker.fencing_generation)
        {
            return None;
        }
        slot.counts
    }
}

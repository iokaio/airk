// SPDX-License-Identifier: Apache-2.0
//! Coherent bounded source-intent/job observations, independent of indexed evidence.
use super::ServiceRegistry;
use airk_core::{
    identity::Sha256Digest,
    index_freshness::{
        AttemptOutcome, FailureCode, RefreshJob, SourceAttempt, SourceObservation, WatchEvidence,
        WatchOpening,
    },
    service::{JobKind, JobOutcome, ProjectBinding},
    service_watch::{
        NATIVE_WATCH_PROVES_CONTINUITY, WatchBackend, WatchFailure, WatchObservation, WatchReading,
    },
};
use anyhow::{Result, ensure};
use rusqlite::OptionalExtension;

/// Work that reconciles the saved files of a project `j.project`.
const RECONCILES: &str =
    "(j.kind IN('index','reconcile','rebuild') OR (j.kind='repair' AND s.job IS NOT NULL))";

impl ServiceRegistry {
    /// Take the ordinary source sample without waiting for SQLite locks.
    /// Used during activation, where unavailable metadata must not refuse a read.
    pub fn try_source_freshness(
        &self,
        project: ProjectBinding,
        now_ms: u64,
        reading: Option<WatchReading>,
    ) -> Result<SourceObservation> {
        let _busy = super::scope::busy_scope(Some(super::scope::scope_now()), None);
        self.source_freshness(project, now_ms, reading)
    }

    /// One folder's jobs, requests and watcher, for the kernel to set against
    /// its stored reconciliation. The supervisor forwards this content-free
    /// sample through fenced worker control; retrieval never opens the service
    /// registry.
    ///
    /// Read `reading` from the watcher before this call. A notice leaves the
    /// watcher only after it is recorded here, so it is then seen in at least
    /// one of the two.
    pub fn source_freshness(
        &self,
        project: ProjectBinding,
        now_ms: u64,
        reading: Option<WatchReading>,
    ) -> Result<SourceObservation> {
        let tx = self.connection.unchecked_transaction()?;
        let watched = self.watch(project)?;
        // Registry admission already bounds all jobs to 1,024. Only one bounded
        // latest outcome and scalar aggregates cross this adapter boundary.
        // The retained summary of a rotated job has no attempt number.
        let latest: Option<(String, String, Vec<u8>, Option<u32>)> = tx.query_row(
            &format!("SELECT job,state,outcome,attempts FROM (SELECT j.seq,substr(j.id,1,65) AS job,substr(j.state,1,33) AS state,substr(j.outcome,1,2049) AS outcome,j.attempts FROM service_jobs j LEFT JOIN service_job_source s ON s.job=j.id WHERE j.project=?1 AND j.outcome IS NOT NULL AND {RECONCILES} UNION ALL SELECT seq,substr(job,1,65),substr(state,1,33),substr(outcome,1,2049),NULL FROM service_source_outcomes WHERE project=?1) ORDER BY seq DESC,attempts IS NULL LIMIT 1"),
            [project.to_string()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))).optional()?;
        let attempt = latest
            .map(|(job, state, outcome, number)| attempt(&job, &state, &outcome, number))
            .transpose()?;
        // A job that a departed worker left behind is waiting, not running.
        let fencing = i64::try_from(watched.project.fencing_generation)?;
        let (outstanding, running_reconcile): (bool, Option<String>) = tx.query_row(
            &format!("SELECT coalesce(max(j.state IN('pending','running')),0),max(CASE WHEN j.state='running' AND j.epoch=?2 THEN j.id END) FROM service_jobs j LEFT JOIN service_job_source s ON s.job=j.id WHERE j.project=?1 AND {RECONCILES}"),
            rusqlite::params![project.to_string(), fencing],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let running: Option<(Sha256Digest, JobKind)> = if let Some(id) = running_reconcile {
            let job_id: Sha256Digest = id.parse()?;
            let kind: String =
                tx.query_row("SELECT kind FROM service_jobs WHERE id=?1", [id], |row| {
                    row.get(0)
                })?;
            Some((
                job_id,
                JobKind::from_code(&kind)
                    .ok_or_else(|| anyhow::anyhow!("unknown running job kind: {kind}"))?,
            ))
        } else {
            tx.query_row(
                "SELECT id,kind FROM service_jobs WHERE project=?1 AND state='running' AND epoch=?2 ORDER BY seq DESC LIMIT 1",
                rusqlite::params![project.to_string(), fencing],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?
            .map(|(id, kind)| {
                Ok::<_, anyhow::Error>((
                    id.parse()?,
                    JobKind::from_code(&kind)
                        .ok_or_else(|| anyhow::anyhow!("unknown running job kind: {kind}"))?,
                ))
            })
            .transpose()?
        };
        let paused = watched.project.paused
            || running
                .map(|(job, _)| super::maintenance::job_control(&tx, job))
                .transpose()?
                .is_some_and(|(paused, _)| paused);
        let runs_while_paused = running
            .map(|(job, kind)| super::jobs::job_runs_while_paused_in(&tx, job, kind))
            .transpose()?
            .unwrap_or(false);
        let active = running
            .filter(|_| !paused || runs_while_paused)
            .map(|(job, kind)| self.refresh_job(&tx, project, job, kind))
            .transpose()?;
        let intent = &watched.observation;
        let watch = evidence(intent, NATIVE_WATCH_PROVES_CONTINUITY);
        let reading = supported(&watched, watch, reading);
        let observation = SourceObservation {
            observed_unix_ms: now_ms,
            watch,
            configuration_epoch: watched.configuration_epoch,
            reading,
            pending: outstanding
                || intent.requested_revision > intent.completed_revision
                || reading.is_some_and(|reading| reading.pending),
            paused,
            active,
            attempt,
        };
        observation.validate()?;
        tx.commit()?;
        Ok(observation)
    }

    /// Whether a scan of the folder's files waits or runs.
    pub fn has_unsettled_scan(&self, project: ProjectBinding) -> Result<bool> {
        Ok(self.connection.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM service_jobs j LEFT JOIN service_job_source s ON s.job=j.id WHERE j.project=?1 AND j.state IN('pending','running') AND {RECONCILES})"),
            [project.to_string()],
            |row| row.get(0),
        )?)
    }

    /// How the folder is watched now, for a scan that is about to start. Read
    /// `reading` from the watcher before this call.
    pub fn watch_opening(
        &self,
        project: ProjectBinding,
        reading: Option<WatchReading>,
    ) -> Result<WatchOpening> {
        let watched = self.watch(project)?;
        let mode = evidence(&watched.observation, NATIVE_WATCH_PROVES_CONTINUITY);
        Ok(WatchOpening {
            mode,
            configuration_epoch: watched.configuration_epoch,
            mark: supported(&watched, mode, reading).map(|reading| reading.mark),
        })
    }

    /// Real progress for this exact running job across all phases (Decision 196).
    fn refresh_job(
        &self,
        tx: &rusqlite::Connection,
        project: ProjectBinding,
        job: Sha256Digest,
        kind: JobKind,
    ) -> Result<RefreshJob> {
        let record = super::jobs::record(tx, job)?;
        let work = record.work;
        let can_stop = record.can_stop;
        let retry = record.retry;
        let observed = self
            .progress_observation(project)
            .ok()
            .flatten()
            .filter(|observed| {
                observed.progress.job == job
                    && observed.job.state == airk_core::service::JobState::Running
                    && observed.worker.fencing_generation == observed.current_fencing_generation
                    && observed.job.fencing_generation == observed.worker.fencing_generation
            })
            .map(|observed| observed.progress);
        let Some(progress) = observed else {
            return Ok(RefreshJob {
                kind: Some(kind),
                work,
                can_stop,
                retry,
                ..RefreshJob::simple(job, 0, None)
            });
        };
        let effective_work = work.unwrap_or(airk_core::service_progress::JobWork::Recovering);
        let (processed, total, unit) =
            super::progress::progress_count_and_unit(effective_work, kind, &progress);
        Ok(RefreshJob {
            job_id: job,
            kind: Some(kind),
            work,
            phase: Some(progress.phase),
            activity: progress.activity,
            unit,
            can_stop,
            retry,
            processed,
            total,
            elapsed_ms: Some(progress.elapsed_ms),
            unpaused_idle_ms: Some(progress.unpaused_idle_ms),
            stalled: progress.stalled,
        })
    }
}

/// The part of a watcher's report that the registry also stands for.
fn supported(
    watched: &super::WatchProject,
    mode: WatchEvidence,
    reading: Option<WatchReading>,
) -> Option<WatchReading> {
    let intent = &watched.observation;
    let mut reading = reading.filter(|reading| {
        intent.enabled && reading.mark.configuration_epoch == watched.configuration_epoch
    })?;
    // The change count stays a fact. An epoch speaks only for a watch that the
    // registry also records as complete.
    if mode != WatchEvidence::Native || intent.backend != WatchBackend::Native {
        reading.mark.gap_epoch = None;
        reading.roots = None;
        reading.closed = None;
    }
    Some(reading)
}

fn attempt(job: &str, state: &str, outcome: &[u8], number: Option<u32>) -> Result<SourceAttempt> {
    ensure!(outcome.len() <= 2048, "oversized source outcome");
    let (outcome, publication, failure) = match (state, serde_json::from_slice(outcome)?) {
        ("succeeded", JobOutcome::Succeeded { revision }) => {
            (AttemptOutcome::Succeeded, revision, None)
        }
        ("failed", JobOutcome::Failed { code }) => (
            AttemptOutcome::Failed,
            None,
            Some(FailureCode::of_job(&code)),
        ),
        ("canceled", JobOutcome::Canceled) => (AttemptOutcome::Canceled, None, None),
        _ => anyhow::bail!("source outcome disagrees with state"),
    };
    Ok(SourceAttempt {
        job: Some(job.parse()?),
        attempt: number,
        outcome,
        publication,
        failure,
    })
}

/// Whether watching may vouch for the folder at all. `proves_continuity` is
/// this operating system's answer.
fn evidence(intent: &WatchObservation, proves_continuity: bool) -> WatchEvidence {
    if !intent.enabled {
        return WatchEvidence::Off;
    }
    let too_large = matches!(
        intent.failure,
        Some(
            WatchFailure::RootLimit
                | WatchFailure::ProjectDirectoryLimit
                | WatchFailure::GlobalDirectoryLimit
                | WatchFailure::ProjectPathBytesLimit
                | WatchFailure::GlobalPathBytesLimit
                | WatchFailure::ScanEntryLimit
                | WatchFailure::DepthLimit
                | WatchFailure::PathLengthLimit
        )
    );
    if too_large || !proves_continuity {
        WatchEvidence::Polled
    } else {
        WatchEvidence::Native
    }
}

#[cfg(test)]
mod tests;

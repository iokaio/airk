// SPDX-License-Identifier: Apache-2.0
//! Bounded recovery metadata. Existing jobs and receipts remain authoritative.
use super::ServiceRegistry;
use airk_core::{
    identity::Sha256Digest,
    service::{JobKind, JobOutcome, JobState, ProjectBinding},
    service_console::RecoveryObservation,
};
use anyhow::{Result, ensure};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

// Automatic audits yield to runnable foreground work. A waiting helper, paused
// plan or removed registration cannot indefinitely suppress other projects.
pub(super) const ELIGIBLE: &str = "NOT EXISTS(
 SELECT 1 FROM service_job_recovery r WHERE r.job=j.id AND r.waiting=1)
 AND NOT EXISTS(SELECT 1 FROM service_background_audit a
 WHERE a.job=j.id AND a.manual=0 AND (a.blocked IS NOT NULL
 OR a.next_ms>CAST(unixepoch('subsec')*1000 AS INTEGER)
 OR (a.intent IS NOT NULL AND (NOT json_valid(CAST(a.intent AS TEXT))
   OR json_type(CAST(a.intent AS TEXT))<>'object'
   OR json_extract(CAST(a.intent AS TEXT),'$.version') IS NOT 1
   OR coalesce(json_extract(CAST(a.intent AS TEXT),'$.suspend_until_ms'),0)>CAST(unixepoch('subsec')*1000 AS INTEGER)))
 OR EXISTS(SELECT 1 FROM service_jobs f JOIN projects fp ON fp.binding=f.project
 WHERE f.state='pending'
 AND (fp.paused=0 OR f.kind IN('inspect','plan_inspect') OR (f.kind='configure'
   AND EXISTS(SELECT 1 FROM service_configuration fc WHERE fc.job=f.id
   AND json_extract(CAST(fc.payload AS TEXT),'$.request.configuration.operation')
       IN('unregister','prepare_derived_cleanup','delete_derived'))))
 AND (fp.registered=1 OR (f.kind='configure' AND EXISTS(
   SELECT 1 FROM service_configuration fc WHERE fc.job=f.id
   AND json_extract(CAST(fc.payload AS TEXT),'$.request.configuration.operation')
       IN('prepare_derived_cleanup','delete_derived'))))
 AND NOT EXISTS(SELECT 1 FROM service_job_recovery fr WHERE fr.job=f.id AND fr.waiting=1)
 AND (f.kind NOT IN('plan_inspect','repair') OR EXISTS(
   SELECT 1 FROM service_plan_jobs fl JOIN service_plans p2 ON p2.id=fl.plan
   JOIN service_plan_items fm ON fm.plan=fl.plan AND fm.project=fl.project
   WHERE fl.job=f.id AND p2.paused=0 AND p2.canceled=0
   AND ((f.kind='plan_inspect' AND p2.phase='planning' AND fm.phase IN('inspect_queued','inspecting'))
     OR (f.kind='repair' AND p2.phase='running' AND fm.phase IN('action_queued','running')))))
 AND NOT EXISTS(SELECT 1 FROM service_background_audit fa WHERE fa.job=f.id AND fa.manual=0))))";

/// The reason of a source check that waits for its folder's startup delay.
/// It is no recovery: status leaves it out, and the job's claim removes it.
pub(super) const STARTUP_CHECK: &str = "startup_check";

/// Companion scope prefix in `service_recovery_budget` for durable growing
/// automatic retry backoff (`failures` stays `0`, so schema 15 stays valid).
pub const SOURCE_BACKOFF_PREFIX: &str = "source_backoff:";

const SOURCE_BACKOFF_BYTES: usize = 128;

/// Longest automatic retry interval for held in-use files (5 minutes).
pub const IN_USE_MAX_INTERVAL_MS: u64 = 300_000;
/// Longest automatic retry interval for non-size source failures (30 minutes).
pub const FAILURE_MAX_INTERVAL_MS: u64 = 1_800_000;
/// Automatic retry interval after a size-limit failure with no folder change (24 hours).
pub const SIZE_LIMIT_IDLE_INTERVAL_MS: u64 = 86_400_000;
/// Automatic retry wait after a size-limit failure when the folder changed (1 hour).
pub const SIZE_LIMIT_CHANGE_COOLDOWN_MS: u64 = 3_600_000;

/// Single canonical classifier for folder size-limit failures (Decision 199 /
/// Decision 200). The large-folder pair joins here when deciding whether to
/// apply an automatic exclusion adjustment.
pub fn is_source_limit_failure(code: &str) -> bool {
    airk_core::index_freshness::FailureCode::of_job(code)
        == airk_core::index_freshness::FailureCode::SourceLimitExceeded
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceBackoffKind {
    InUse,
    Failure,
    SizeLimit,
}

impl SourceBackoffKind {
    /// Idle automatic retry interval (counting from the end of the last attempt).
    pub const fn idle_interval_ms(self, step: u32) -> u64 {
        match self {
            Self::InUse => match step {
                0 | 1 => 15_000,
                2 => 30_000,
                3 => 60_000,
                4 => 120_000,
                _ => IN_USE_MAX_INTERVAL_MS,
            },
            Self::Failure => match step {
                0 | 1 => 10_000,
                2 => 20_000,
                3 => 60_000,
                4 => 120_000,
                5 => 300_000,
                6 => 900_000,
                _ => FAILURE_MAX_INTERVAL_MS,
            },
            Self::SizeLimit => SIZE_LIMIT_IDLE_INTERVAL_MS,
        }
    }

    /// Minimum waiting time after a real folder change (counting from the end
    /// of the last attempt).
    pub const fn change_cooldown_ms(self, step: u32) -> u64 {
        match self {
            Self::InUse => 15_000,
            Self::Failure => match step {
                0..=3 => 30_000,
                4 => 60_000,
                5 => 120_000,
                _ => 300_000,
            },
            Self::SizeLimit => SIZE_LIMIT_CHANGE_COOLDOWN_MS,
        }
    }

    /// Matching upper limit for the wall-clock rollback guard.
    pub const fn cap_ms(self) -> u64 {
        match self {
            Self::InUse => IN_USE_MAX_INTERVAL_MS,
            Self::Failure => FAILURE_MAX_INTERVAL_MS,
            Self::SizeLimit => SIZE_LIMIT_IDLE_INTERVAL_MS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceBackoff {
    pub kind: SourceBackoffKind,
    pub step: u32,
    pub last_ms: u64,
}

pub(super) fn source_backoff_scope(project: ProjectBinding) -> String {
    format!("{SOURCE_BACKOFF_PREFIX}{project}")
}

pub(super) fn read_source_backoff(
    connection: &rusqlite::Connection,
    project: ProjectBinding,
) -> Result<Option<(SourceBackoff, u64, u64)>> {
    let row: Option<(String, i64, i64)> = connection
        .query_row(
            "SELECT engine,next_ms,started_ms FROM service_recovery_budget WHERE scope=?1",
            [source_backoff_scope(project)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((engine, next_ms, started_ms)) = row else {
        return Ok(None);
    };
    let backoff: SourceBackoff = serde_json::from_str(&engine)?;
    Ok(Some((
        backoff,
        u64::try_from(next_ms)?,
        u64::try_from(started_ms)?,
    )))
}

/// Advance durable growing backoff at the end of a source attempt. Switching
/// between `InUse` and `Failure` preserves the step; `SizeLimit` jumps straight
/// to step 7 with no quick attempts, and whatever follows it starts at step 1.
/// So does the first attempt after [`end_source_wait`]. If `changed_during_scan` is true, the next
/// deadline uses the shorter change cooldown rather than the full idle wait.
pub(super) fn advance_source_backoff(
    connection: &rusqlite::Connection,
    project: ProjectBinding,
    kind: SourceBackoffKind,
    now_ms: u64,
    changed_during_scan: bool,
) -> Result<u64> {
    let of_size = |kind| kind == SourceBackoffKind::SizeLimit;
    let continued = read_source_backoff(connection, project)
        .ok()
        .flatten()
        .filter(|(prev, _, _)| prev.step > 0 && of_size(prev.kind) == of_size(kind));
    let step = match kind {
        SourceBackoffKind::SizeLimit => 7,
        SourceBackoffKind::InUse | SourceBackoffKind::Failure => {
            continued.map_or(1, |(prev, _, _)| prev.step.saturating_add(1).min(7))
        }
    };
    let idle = kind.idle_interval_ms(step);
    let wait_ms = if changed_during_scan {
        kind.change_cooldown_ms(step).min(idle)
    } else {
        idle
    };
    let next_ms = now_ms.saturating_add(wait_ms);
    let started_ms = continued.map_or(now_ms, |(_, _, started)| started);
    let engine = serde_json::to_string(&SourceBackoff {
        kind,
        step,
        last_ms: now_ms,
    })?;
    ensure!(
        engine.len() <= SOURCE_BACKOFF_BYTES,
        "source backoff payload exceeds bound"
    );
    connection.execute(
        "INSERT INTO service_recovery_budget VALUES(?1,?2,0,?3,?4,0) \
         ON CONFLICT(scope) DO UPDATE SET engine=excluded.engine,failures=0,next_ms=excluded.next_ms,started_ms=excluded.started_ms,suppressed=0",
        params![
            source_backoff_scope(project),
            engine,
            i64::try_from(next_ms)?,
            i64::try_from(started_ms)?,
        ],
    )?;
    connection.execute(
        "UPDATE service_watch SET next_ms=?1 WHERE project=?2",
        params![i64::try_from(next_ms)?, project.to_string()],
    )?;
    Ok(next_ms)
}

/// Shorten an active backoff deadline to the kind's change cooldown without
/// resetting `step`. Returns `None` when no backoff is active.
pub(super) fn clamp_source_backoff_on_event(
    connection: &rusqlite::Connection,
    project: ProjectBinding,
) -> Result<Option<u64>> {
    let Some((backoff, current_next_ms, _)) =
        read_source_backoff(connection, project).ok().flatten()
    else {
        return Ok(None);
    };
    let cooled = backoff
        .last_ms
        .saturating_add(backoff.kind.change_cooldown_ms(backoff.step));
    let next_ms = current_next_ms.min(cooled);
    let next_i64 = i64::try_from(next_ms)?;
    connection.execute(
        "UPDATE service_recovery_budget SET next_ms=?1 WHERE scope=?2",
        params![next_i64, source_backoff_scope(project)],
    )?;
    connection.execute(
        "UPDATE service_recovery_budget SET next_ms=min(next_ms,?1) WHERE scope=?2",
        params![next_i64, format!("source:{project}")],
    )?;
    Ok(Some(next_ms))
}

/// Replace unreadable waits at startup. The caller logs the returned reasons
/// after this transaction commits.
pub(super) fn repair_source_backoffs(
    transaction: &rusqlite::Transaction<'_>,
    now_ms: u64,
) -> Result<Vec<(String, String)>> {
    let mut statement = transaction.prepare(&format!(
        "SELECT scope, CASE WHEN typeof(engine)='text' AND length(CAST(engine AS BLOB))<={SOURCE_BACKOFF_BYTES}
         THEN CAST(engine AS BLOB) END,
         typeof(next_ms)='integer' AND next_ms>=0 AND typeof(started_ms)='integer' AND started_ms>=0
         FROM service_recovery_budget WHERE scope GLOB 'source_backoff:*' ORDER BY scope"
    ))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<Vec<u8>>>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut damaged = Vec::new();
    for (scope, engine, times_valid) in rows {
        let project = scope.strip_prefix(SOURCE_BACKOFF_PREFIX).unwrap_or(&scope);
        let error = match engine {
            Some(engine) if times_valid => match serde_json::from_slice::<SourceBackoff>(&engine) {
                Ok(_) => continue,
                Err(error) => error.to_string(),
            },
            _ => "invalid source_backoff storage metadata".into(),
        };
        if let Ok(binding) = project.parse::<ProjectBinding>() {
            clear_source_backoff(transaction, binding)?;
            advance_source_backoff(
                transaction,
                binding,
                SourceBackoffKind::Failure,
                now_ms,
                false,
            )?;
        }
        damaged.push((
            project.into(),
            format!("damaged source_backoff row: {error}"),
        ));
    }
    Ok(damaged)
}

/// The exclusions of the folder changed, so the failure that the wait follows
/// says nothing about the next scan. The next automatic attempt is due, and its
/// result starts at step 1 again (the stored step is 0). The row stays, because
/// it asks for that attempt when no change was seen. A retry that the user
/// canceled stays canceled.
pub(super) fn end_source_wait(
    connection: &rusqlite::Connection,
    project: ProjectBinding,
) -> Result<()> {
    let Some((backoff, next_ms, _)) = read_source_backoff(connection, project).ok().flatten()
    else {
        return Ok(());
    };
    let due = i64::try_from(next_ms.min(backoff.last_ms))?;
    let engine = serde_json::to_string(&SourceBackoff { step: 0, ..backoff })?;
    connection.execute(
        "UPDATE service_recovery_budget SET engine=?1,next_ms=?2 WHERE scope=?3",
        params![engine, due, source_backoff_scope(project)],
    )?;
    connection.execute(
        "UPDATE service_recovery_budget SET next_ms=?1 WHERE scope=?2",
        params![due, format!("source:{project}")],
    )?;
    connection.execute(
        "UPDATE service_watch SET next_ms=?1 WHERE project=?2",
        params![due, project.to_string()],
    )?;
    Ok(())
}

pub(super) fn clear_source_backoff(
    connection: &rusqlite::Connection,
    project: ProjectBinding,
) -> Result<()> {
    connection.execute(
        "DELETE FROM service_recovery_budget WHERE scope=?1",
        [source_backoff_scope(project)],
    )?;
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecoveryCondition {
    Delay,
    Source,
    Capacity {
        required: u64,
    },
    Quota {
        required: u64,
        scope: crate::quota::PressureScope,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::ProjectLease;
    use airk_core::{
        identity::Incarnation,
        service::{ProjectRegistration, RequestKey},
        service_configuration::{ConfigurationRequest, ProjectConfiguration},
    };
    fn nonce(n: u8) -> Incarnation {
        Incarnation::from_bytes([n; 16])
    }
    fn digest(n: u8) -> Sha256Digest {
        Sha256Digest::from_bytes([n; 32])
    }
    fn fixture() -> Result<(tempfile::TempDir, ServiceRegistry, ProjectLease, RequestKey)> {
        let root = tempfile::tempdir()?;
        let mut registry = ServiceRegistry::open(root.path(), nonce(1))?;
        let project = ProjectRegistration::new(
            "/recovery-source".into(),
            "/recovery-data".into(),
            "recovery".into(),
        )?;
        registry.register(&project)?;
        let mut lease = ProjectLease::acquire(root.path(), project.binding)?;
        registry.admit_worker(&mut lease)?;
        let (namespace, epoch) = registry.request_epoch()?;
        Ok((
            root,
            registry,
            lease,
            RequestKey {
                namespace,
                epoch,
                nonce: nonce(2),
            },
        ))
    }
    #[test]
    fn damaged_selection_rebuild_can_requeue_only_its_first_claim() -> Result<()> {
        let (root, mut registry, lease, key) = fixture()?;
        let project = lease.identity().0;
        let service = nonce(1);
        let job = registry.enqueue(project, nonce(3), &key, JobKind::Rebuild)?;
        let first = registry.claim_job_id(&lease, job.id)?.unwrap();
        assert_eq!((first.state, first.attempts), (JobState::Running, 1));
        assert!(registry.requeue_damaged_selection_rebuild(&lease, job.id, service, digest(8))?);
        let queued = registry.job(job.id)?;
        assert_eq!((queued.state, queued.attempts), (JobState::Pending, 1));

        drop(lease);
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), service)?;
        let mut successor = ProjectLease::acquire(root.path(), project)?;
        registry.admit_worker(&mut successor)?;
        let restarted = registry.claim_job_id(&successor, job.id)?.unwrap();
        assert_eq!(
            (restarted.state, restarted.attempts),
            (JobState::Running, 2)
        );
        assert!(
            !registry.requeue_damaged_selection_rebuild(&successor, job.id, service, digest(8))?,
            "a second report of selection damage requeued the same job"
        );
        let still_running = registry.job(job.id)?;
        assert_eq!(
            (still_running.state, still_running.attempts),
            (JobState::Running, 2)
        );
        assert!(registry.next_pending_job(project)?.is_none());
        Ok(())
    }

    #[test]
    fn damaged_selection_report_cannot_requeue_a_rebuild_with_a_cancellation_request() -> Result<()>
    {
        let (_root, mut registry, lease, key) = fixture()?;
        let project = lease.identity().0;
        let service = nonce(1);
        let job = registry.enqueue(project, nonce(3), &key, JobKind::Rebuild)?;
        let first = registry.claim_job_id(&lease, job.id)?.unwrap();
        assert_eq!((first.state, first.attempts), (JobState::Running, 1));

        assert_eq!(
            registry.request_user_cancellation(job.id)?.state,
            JobState::Running
        );
        assert!(registry.cancellation_requested(job.id)?);
        assert!(
            !registry.requeue_damaged_selection_rebuild(&lease, job.id, service, digest(8))?,
            "reported selection damage requeued a rebuild after its cancellation request"
        );
        assert_eq!(registry.job(job.id)?.state, JobState::Running);
        assert!(registry.next_pending_job(project)?.is_none());

        registry.complete_job(&lease, job.id, JobOutcome::Canceled)?;
        let canceled = registry.job(job.id)?;
        assert_eq!((canceled.state, canceled.attempts), (JobState::Canceled, 1));
        assert_eq!(canceled.outcome, Some(JobOutcome::Canceled));
        Ok(())
    }

    #[test]
    fn deferred_job_keeps_receipt_survives_restart_and_waiting_does_not_consume_attempts()
    -> Result<()> {
        let (root, mut registry, lease, key) = fixture()?;
        let project = lease.identity().0;
        let accepted = registry.enqueue(project, nonce(3), &key, JobKind::Index)?;
        registry.claim_job(&lease)?.unwrap();
        assert!(registry.defer_job_failure(
            &lease,
            accepted.id,
            "source_unavailable",
            &RecoveryCondition::Source,
            100
        )?);
        assert!(registry.next_pending_job(project)?.is_none());
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(9))?;
        for tick in [10000, 40000, 70000] {
            registry.check_recovery(accepted.id, false, tick)?;
            assert_eq!(registry.job(accepted.id)?.attempts, 1);
        }
        assert_eq!(
            registry.request_receipt(nonce(3), &key)?.0.unwrap().id,
            accepted.id
        );
        registry.pause(project, true)?;
        registry.check_recovery(accepted.id, true, 100000)?;
        assert!(registry.next_pending_job(project)?.is_none());
        registry.pause(project, false)?;
        registry.check_recovery(accepted.id, true, 100001)?;
        assert_eq!(registry.claim_job(&lease)?.unwrap().attempts, 2);
        registry.complete_job(
            &lease,
            accepted.id,
            JobOutcome::Succeeded { revision: None },
        )?;
        assert_eq!(
            registry
                .recovery_observations(project)?
                .last()
                .unwrap()
                .state,
            "recovered"
        );
        Ok(())
    }
    /// While a folder waits for its startup delay, status shows its check as
    /// pending and nothing as failed: no failed attempt, no recovery, no budget
    /// charge. Once the check ran, no recovery is left behind either.
    #[test]
    fn status_reports_no_failure_while_a_check_waits_for_the_service_start() -> Result<()> {
        use airk_core::index_freshness::AttemptOutcome;
        let (_root, mut registry, lease, key) = fixture()?;
        let project = lease.identity().0;
        let before = registry.enqueue(project, nonce(3), &key, JobKind::Index)?;
        registry.claim_job(&lease)?.unwrap();
        registry.complete_job(&lease, before.id, JobOutcome::Succeeded { revision: None })?;
        let waiting = registry.enqueue_internal(project, nonce(3), JobKind::Index, nonce(4))?;
        registry.claim_job_id(&lease, waiting.id)?.unwrap();
        registry.defer_startup_check(&lease, waiting.id, 50_000, 1_000)?;

        let status = registry.source_freshness(project, 2_000, None)?;
        assert!(status.pending, "the check is still to come");
        let last = status.attempt.expect("the earlier check");
        assert_eq!(last.job, Some(before.id));
        assert_eq!(last.outcome, AttemptOutcome::Succeeded);
        assert!(last.failure.is_none());
        assert!(registry.recovery_observations(project)?.is_empty());
        let charged: i64 = registry.connection.query_row(
            "SELECT count(*) FROM service_recovery_budget",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(charged, 0);

        registry.check_recovery(waiting.id, true, 50_000)?;
        assert_eq!(registry.claim_job(&lease)?.unwrap().id, waiting.id);
        registry.complete_job(&lease, waiting.id, JobOutcome::Succeeded { revision: None })?;
        assert!(registry.recovery_observations(project)?.is_empty());
        let rows: i64 = registry.connection.query_row(
            "SELECT count(*) FROM service_job_recovery",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(rows, 0, "the claim removed the wait");
        Ok(())
    }
    #[test]
    fn cancellation_and_cross_job_stall_budget_win_over_recovery() -> Result<()> {
        let (_root, mut registry, lease, mut key) = fixture()?;
        let project = lease.identity().0;
        let first = registry.enqueue(project, nonce(3), &key, JobKind::Index)?;
        registry.claim_job(&lease)?;
        assert!(registry.defer_job_failure(
            &lease,
            first.id,
            "work_stalled",
            &RecoveryCondition::Delay,
            1
        )?);
        registry.cancel_pending(first.id)?;
        registry.check_recovery(first.id, true, 90000)?;
        assert_eq!(registry.job(first.id)?.state, JobState::Canceled);
        let next = registry.enqueue_internal(project, nonce(3), JobKind::Index, nonce(4))?;
        registry.claim_job(&lease)?;
        assert!(!registry.defer_job_failure(
            &lease,
            next.id,
            "work_stalled",
            &RecoveryCondition::Delay,
            90001
        )?);
        assert!(!registry.defer_job_failure(
            &lease,
            next.id,
            "protected_source_boundary",
            &RecoveryCondition::Delay,
            90001
        )?);
        registry.complete_job(
            &lease,
            next.id,
            JobOutcome::Failed {
                code: "work_stalled".into(),
            },
        )?;
        key.nonce = nonce(5);
        let explicit = registry.enqueue(project, nonce(3), &key, JobKind::Index)?;
        registry.claim_job_id(&lease, explicit.id)?.unwrap();
        assert!(registry.defer_job_failure(
            &lease,
            explicit.id,
            "work_stalled",
            &RecoveryCondition::Delay,
            90002
        )?);
        Ok(())
    }
    #[test]
    fn retry_budget_and_explicit_helper_stop_survive_restart() -> Result<()> {
        let (root, mut registry, lease, _) = fixture()?;
        let scope = lease.identity().0.to_string();
        for i in 1..=4 {
            assert_eq!(
                registry
                    .recovery_failed(&scope, digest(3), i * 1000)?
                    .failures,
                (i as u32).min(3)
            );
        }
        registry.suppress_helper_recovery(digest(3))?;
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(8))?;
        assert_eq!(registry.recovery_budget(&scope, digest(3))?.failures, 3);
        assert_eq!(registry.recovery_budget(&scope, digest(4))?.failures, 0);
        assert!(registry.recovery_budget("helper", digest(4))?.suppressed);
        registry.reset_recovery_budget(&scope)?;
        assert_eq!(registry.recovery_budget(&scope, digest(3))?.failures, 0);
        Ok(())
    }

    #[test]
    fn helper_cooldown_cas_preserves_incident_start_across_bursts_and_restart() -> Result<()> {
        let (root, mut registry, _lease, _) = fixture()?;
        assert!(registry.helper_recovery_snapshot()?.is_none());
        let engine = digest(3);
        for tick in [100, 200, 300] {
            registry.recovery_failed("helper", engine, tick)?;
        }
        let exhausted = registry.helper_recovery_snapshot()?.unwrap();
        assert_eq!(exhausted.failures, 3);
        assert_eq!(exhausted.started_ms, 100);
        assert_eq!(exhausted.next_ms, 60_300);
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(8))?;
        assert_eq!(
            registry.helper_recovery_snapshot()?,
            Some(exhausted.clone())
        );
        // The supervisor owns fake monotonic cooldown eligibility. Store changes
        // only the exhausted burst, not the incident's original wall-clock start.
        assert!(registry.resume_helper_after_cooldown(engine, &exhausted)?);
        let resumed = registry.helper_recovery_snapshot()?.unwrap();
        assert_eq!(resumed.failures, 0);
        assert_eq!(resumed.next_ms, 0);
        assert_eq!(resumed.started_ms, exhausted.started_ms);
        assert!(!registry.resume_helper_after_cooldown(engine, &exhausted)?);
        assert!(!registry.resume_helper_after_cooldown(engine, &resumed)?);
        // Even a backward wall clock cannot reset the ongoing incident history.
        for tick in [50, 60, 70] {
            registry.recovery_failed("helper", engine, tick)?;
        }
        let second = registry.helper_recovery_snapshot()?.unwrap();
        assert_eq!(second.started_ms, 100);
        assert_eq!(second.failures, 3);
        assert!(registry.resume_helper_after_cooldown(engine, &second)?);
        let healthy = registry.helper_recovery_snapshot()?.unwrap();
        assert!(registry.clear_helper_recovery(engine, &healthy, HelperRecoveryClear::Healthy)?);
        assert!(registry.helper_recovery_snapshot()?.is_none());
        assert!(!registry.clear_helper_recovery(engine, &healthy, HelperRecoveryClear::Healthy)?);
        Ok(())
    }

    #[test]
    fn helper_mutations_compare_every_saved_field_and_ignore_other_scopes() -> Result<()> {
        let (root, mut registry, lease, _) = fixture()?;
        let engine = digest(3);
        let scope = lease.identity().0.to_string();
        registry.recovery_failed(&scope, engine, 5)?;
        registry.recovery_failed(&scope, engine, 6)?;
        registry.recovery_failed(&scope, engine, 7)?;
        for tick in [100, 200, 300] {
            registry.recovery_failed("helper", engine, tick)?;
        }
        let expected = registry.helper_recovery_snapshot()?.unwrap();
        let mut variants = vec![expected.clone(); 5];
        variants[0].engine = digest(4);
        variants[1].failures = 2;
        variants[2].next_ms += 1;
        variants[3].started_ms += 1;
        variants[4].suppressed = true;
        for stale in variants {
            assert!(!registry.resume_helper_after_cooldown(engine, &stale)?);
            assert!(!registry.clear_helper_recovery(
                engine,
                &stale,
                HelperRecoveryClear::Healthy
            )?);
            assert!(!registry.clear_helper_recovery(
                digest(9),
                &stale,
                HelperRecoveryClear::EngineChanged
            )?);
            assert_eq!(registry.helper_recovery_snapshot()?, Some(expected.clone()));
        }
        // A different registry writer can invalidate the observation while this
        // connection remains open; no cached in-memory comparison grants mutation.
        let mut writer = ServiceRegistry::open(root.path(), nonce(8))?;
        writer.recovery_failed("helper", engine, 400)?;
        let newer = writer.helper_recovery_snapshot()?.unwrap();
        assert!(!registry.resume_helper_after_cooldown(engine, &expected)?);
        assert!(!registry.clear_helper_recovery(
            engine,
            &expected,
            HelperRecoveryClear::Healthy
        )?);
        assert_eq!(registry.helper_recovery_snapshot()?, Some(newer.clone()));
        assert!(registry.clear_helper_recovery(engine, &newer, HelperRecoveryClear::Healthy)?);
        let other = registry.recovery_budget(&scope, engine)?;
        assert_eq!(other.failures, 3);
        assert_eq!(
            other.next_ms,
            7 + 8000 + scope.bytes().map(u64::from).sum::<u64>() % 1000
        );
        Ok(())
    }

    #[test]
    fn helper_engine_change_requires_distinct_identity_and_starts_new_incident() -> Result<()> {
        let (_root, mut registry, lease, _) = fixture()?;
        let old = digest(3);
        let new = digest(4);
        registry.recovery_failed("helper", old, 100)?;
        let previous = registry.helper_recovery_snapshot()?.unwrap();
        assert!(!registry.clear_helper_recovery(new, &previous, HelperRecoveryClear::Healthy)?);
        assert!(!registry.clear_helper_recovery(
            old,
            &previous,
            HelperRecoveryClear::EngineChanged
        )?);
        assert!(!registry.resume_helper_after_cooldown(new, &previous)?);
        assert!(registry.clear_helper_recovery(
            new,
            &previous,
            HelperRecoveryClear::EngineChanged
        )?);
        registry.recovery_failed("helper", old, 200)?;
        registry.recovery_failed("helper", old, 300)?;
        registry.recovery_failed("helper", new, 400)?;
        assert_eq!(
            registry.helper_recovery_snapshot()?.unwrap(),
            HelperRecoverySnapshot {
                engine: new,
                failures: 1,
                next_ms: 400 + delay("helper", 1),
                started_ms: 400,
                suppressed: false,
            }
        );
        // Other scope history keeps its existing engine-change semantics.
        let scope = lease.identity().0.to_string();
        registry.recovery_failed(&scope, old, 100)?;
        registry.recovery_failed(&scope, new, 400)?;
        let started: i64 = registry.connection.query_row(
            "SELECT started_ms FROM service_recovery_budget WHERE scope=?1",
            [&scope],
            |r| r.get(0),
        )?;
        assert_eq!(started, 100);
        Ok(())
    }

    #[test]
    fn explicit_helper_stop_survives_late_failures_and_all_automatic_clears() -> Result<()> {
        let (root, mut registry, _lease, _) = fixture()?;
        let engine = digest(3);
        for tick in [100, 200, 300] {
            registry.recovery_failed("helper", engine, tick)?;
        }
        let before_stop = registry.helper_recovery_snapshot()?.unwrap();
        registry.suppress_helper_recovery(engine)?;
        let stopped = registry.helper_recovery_snapshot()?.unwrap();
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(8))?;
        for late_engine in [engine, digest(4)] {
            assert!(
                registry
                    .recovery_failed("helper", late_engine, 900)?
                    .suppressed
            );
            assert_eq!(registry.helper_recovery_snapshot()?, Some(stopped.clone()));
            for expected in [&before_stop, &stopped] {
                assert!(!registry.resume_helper_after_cooldown(late_engine, expected)?);
                for reason in [
                    HelperRecoveryClear::Healthy,
                    HelperRecoveryClear::EngineChanged,
                ] {
                    assert!(!registry.clear_helper_recovery(late_engine, expected, reason)?);
                }
            }
        }
        assert_eq!(registry.helper_recovery_snapshot()?, Some(stopped));
        registry.reset_recovery_budget("helper")?; // Explicit Start remains authoritative.
        registry.recovery_failed("helper", digest(4), 1000)?;
        let restarted = registry.helper_recovery_snapshot()?.unwrap();
        assert!(!restarted.suppressed);
        assert_eq!(restarted.started_ms, 1000);
        assert_eq!(restarted.failures, 1);
        Ok(())
    }

    #[test]
    fn helper_cooldown_observation_waits_while_stop_and_worker_attention_remain_distinct()
    -> Result<()> {
        let (_root, mut registry, lease, _) = fixture()?;
        let project = lease.identity().0;
        for tick in [100, 200, 300] {
            registry.recovery_failed("helper", digest(3), tick)?;
            registry.recovery_failed(&project.to_string(), digest(3), tick)?;
        }
        let observations = registry.recovery_observations(project)?;
        assert_eq!(observations.len(), 2);
        let helper = observations
            .iter()
            .find(|row| row.reason == "helper_unavailable")
            .unwrap();
        assert_eq!(helper.state, "waiting");
        assert_eq!(helper.attempts, 3);
        assert_eq!(helper.limit, 3);
        assert_eq!(helper.next_check_unix_ms, 60_300);
        assert_eq!(helper.started_unix_ms, 100);
        assert!(helper.job.is_none());
        let worker = observations
            .iter()
            .find(|row| row.reason == "worker_unavailable")
            .unwrap();
        assert_eq!(worker.state, "needs_attention");
        assert_eq!(worker.attempts, 3);
        assert_eq!(worker.limit, 3);
        assert_eq!(
            worker.next_check_unix_ms,
            300 + delay(&project.to_string(), 3)
        );
        assert_eq!(worker.started_unix_ms, 100);
        assert!(worker.job.is_none());
        let before = serde_json::to_value(&observations)?;
        registry.suppress_helper_recovery(digest(3))?;
        let stopped = registry.recovery_observations(project)?;
        let mut expected = before;
        for row in expected.as_array_mut().unwrap() {
            if row["reason"] == "helper_unavailable" {
                row["state"] = "stopped".into();
            }
        }
        assert_eq!(serde_json::to_value(stopped)?, expected);
        Ok(())
    }
    #[test]
    fn terminal_source_failures_survive_new_hints_and_restart_until_explicit_retry() -> Result<()> {
        let (root, mut registry, lease, mut key) = fixture()?;
        let project = lease.identity().0;
        registry.configure_watch(project, true)?;
        let epoch = registry.watch(project)?.configuration_epoch;
        let mut failed = None;
        for attempt in 1..=3u8 {
            let now = u64::from(attempt) * 100_000;
            let due = registry.due_source_projects(None, now, 32)?;
            let job = registry.enqueue_source_reconcile(
                project,
                nonce(3),
                nonce(10 + attempt),
                due[0].1,
                now,
            )?;
            registry.claim_job_id(&lease, job.id)?.unwrap();
            registry.complete_job_at(
                &lease,
                job.id,
                JobOutcome::Failed {
                    code: "project_operation_failed".into(),
                },
                now + 1,
            )?;
            failed = Some(job.id);
            registry.source_event(project, epoch, nonce(4), u64::from(attempt))?;
            assert!(
                registry.due_source_projects(None, now + 2, 32)?.is_empty(),
                "source hint bypassed backoff"
            );
        }
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(9))?;
        // After 3 failures (step=3, completed at 300_001, next_ms = 360_001,
        // clamped by source_event to 330_001), the project waits before the
        // deadline and becomes due once the backoff expires.
        assert!(registry.due_source_projects(None, 320_000, 32)?.is_empty());
        assert!(registry.source_failure_waiting(project, 320_000)?);
        assert!(!registry.source_failure_waiting(project, 330_001)?);
        let recovery = registry.recovery_observations(project)?;
        assert!(
            recovery
                .iter()
                .any(|r| r.state == "waiting" && r.job == failed)
        );
        key.nonce = nonce(20);
        let retry = registry.retry_job(failed.unwrap(), nonce(3), &key)?;
        assert!(!registry.source_failure_waiting(project, 320_000)?);
        registry.claim_job_id(&lease, retry.id)?.unwrap();
        registry.complete_job_at(
            &lease,
            retry.id,
            JobOutcome::Succeeded { revision: None },
            1_000_001,
        )?;
        assert!(
            registry
                .recovery_observations(project)?
                .iter()
                .all(|r| r.reason != "project_operation_failed")
        );
        Ok(())
    }
    #[test]
    fn successful_publication_recovery_supersedes_old_attention_without_rewriting_failure()
    -> Result<()> {
        let (_root, mut registry, lease, key) = fixture()?;
        let project = lease.identity().0;
        registry.configure_watch(project, true)?;
        let failed = registry.enqueue(project, nonce(3), &key, JobKind::Index)?;
        registry.claim_job_id(&lease, failed.id)?.unwrap();
        registry.defer_job_failure(
            &lease,
            failed.id,
            "work_stalled",
            &RecoveryCondition::Delay,
            100,
        )?;
        registry.check_recovery(failed.id, true, 100_000)?;
        registry.claim_job_id(&lease, failed.id)?.unwrap();
        registry.complete_job_at(
            &lease,
            failed.id,
            JobOutcome::Failed {
                code: "work_stalled".into(),
            },
            100_001,
        )?;
        assert!(
            registry
                .recovery_observations(project)?
                .iter()
                .any(|r| r.reason == "work_stalled")
        );
        let recovery = registry.enqueue_internal(project, nonce(3), JobKind::Recover, nonce(30))?;
        registry.claim_job_id(&lease, recovery.id)?.unwrap();
        registry.complete_job_at(
            &lease,
            recovery.id,
            JobOutcome::Succeeded {
                revision: Some(airk_core::identity::RevisionToken {
                    incarnation: nonce(1),
                    generation: 1,
                    revision: digest(1),
                }),
            },
            100_002,
        )?;
        assert!(
            registry
                .recovery_observations(project)?
                .iter()
                .all(|r| r.reason != "work_stalled")
        );
        assert_eq!(registry.job(failed.id)?.state, JobState::Failed);
        assert!(!registry.due_source_projects(None, 200_000, 32)?.is_empty());
        Ok(())
    }
    #[test]
    fn scalar_preference_is_durable_before_inspection_and_receipt_lookup_is_read_only() -> Result<()>
    {
        let (root, mut registry, lease, key) = fixture()?;
        let project = lease.identity().0;
        let request = ConfigurationRequest {
            prepare: true,
            incarnation: key.namespace,
            settings: project,
            configuration: ProjectConfiguration::Detail {
                level: airk_core::extraction::IndexDetail::Balanced,
            },
        };
        let job = registry.enqueue_configuration(project, nonce(3), &key, &request, digest(4))?;
        registry.claim_job(&lease)?;
        drop(lease);
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(7))?;
        let mut replacement = ProjectLease::acquire(root.path(), project)?;
        registry.admit_worker(&mut replacement)?;
        registry.recover_jobs(&replacement)?;
        assert_eq!(registry.job(job.id)?.state, JobState::Pending);
        let before = registry.connection.total_changes();
        assert_eq!(
            registry.request_receipt(nonce(3), &key)?.0.unwrap().id,
            job.id
        );
        let unknown = RequestKey {
            namespace: nonce(8),
            epoch: 99,
            nonce: nonce(8),
        };
        let (receipt, expired) = registry.request_receipt(nonce(3), &unknown)?;
        assert!(receipt.is_none() && expired);
        assert_eq!(registry.connection.total_changes(), before);
        let invalid = ConfigurationRequest {
            configuration: ProjectConfiguration::Unregister,
            ..request
        };
        assert!(invalid.validate().is_err());
        Ok(())
    }
}
#[derive(Clone, Debug, Default)]
pub struct RecoveryBudget {
    pub failures: u32,
    pub next_ms: u64,
    pub suppressed: bool,
}
/// Exact persisted helper state, without projecting away another engine's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperRecoverySnapshot {
    pub engine: Sha256Digest,
    pub failures: u32,
    pub next_ms: u64,
    pub started_ms: u64,
    pub suppressed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperRecoveryClear {
    Healthy,
    EngineChanged,
}
pub struct WaitingRecovery {
    pub job: Sha256Digest,
    pub project: ProjectBinding,
    pub condition: RecoveryCondition,
}
fn scope_valid(scope: &str) -> Result<()> {
    ensure!(
        scope == "helper"
            || scope
                .strip_prefix("work:")
                .or_else(|| scope.strip_prefix("source:"))
                .or_else(|| scope.strip_prefix(SOURCE_BACKOFF_PREFIX))
                .unwrap_or(scope)
                .parse::<ProjectBinding>()
                .is_ok(),
        "invalid recovery scope"
    );
    Ok(())
}
fn delay(scope: &str, attempt: u32) -> u64 {
    // Stable bounded jitter; restarting the service cannot shorten the saved deadline.
    if scope == "helper" && attempt >= 3 {
        return 60_000;
    }
    (1u64 << attempt.min(3)) * 1000 + scope.bytes().map(u64::from).sum::<u64>() % 1000
}
impl ServiceRegistry {
    pub fn helper_recovery_snapshot(&self) -> Result<Option<HelperRecoverySnapshot>> {
        let row: Option<(String, u32, i64, i64, bool)> = self.connection.query_row(
            "SELECT engine,failures,next_ms,started_ms,suppressed FROM service_recovery_budget WHERE scope='helper'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        ).optional()?;
        row.map(|(engine, failures, next_ms, started_ms, suppressed)| {
            Ok(HelperRecoverySnapshot {
                engine: engine.parse()?,
                failures,
                next_ms: u64::try_from(next_ms)?,
                started_ms: u64::try_from(started_ms)?,
                suppressed,
            })
        })
        .transpose()
    }

    /// The caller must prove cooldown elapsed using its monotonic observation.
    /// Saved wall-clock deadlines alone do not authorize a new retry burst.
    pub fn resume_helper_after_cooldown(
        &mut self,
        engine: Sha256Digest,
        expected: &HelperRecoverySnapshot,
    ) -> Result<bool> {
        if expected.engine != engine || expected.failures != 3 || expected.suppressed {
            return Ok(false);
        }
        Ok(self.connection.execute(
            "UPDATE service_recovery_budget SET failures=0,next_ms=0 WHERE scope='helper' AND engine=?1 AND failures=?2 AND next_ms=?3 AND started_ms=?4 AND suppressed=?5",
            params![expected.engine.to_string(), expected.failures, i64::try_from(expected.next_ms)?, i64::try_from(expected.started_ms)?, expected.suppressed],
        )? == 1)
    }

    /// Clear only the exact unsuppressed observation justified by the caller.
    /// Explicit Start remains the separate unconditional helper-budget reset.
    pub fn clear_helper_recovery(
        &mut self,
        engine: Sha256Digest,
        expected: &HelperRecoverySnapshot,
        reason: HelperRecoveryClear,
    ) -> Result<bool> {
        if expected.suppressed
            || match reason {
                HelperRecoveryClear::Healthy => expected.engine != engine,
                HelperRecoveryClear::EngineChanged => expected.engine == engine,
            }
        {
            return Ok(false);
        }
        Ok(self.connection.execute(
            "DELETE FROM service_recovery_budget WHERE scope='helper' AND engine=?1 AND failures=?2 AND next_ms=?3 AND started_ms=?4 AND suppressed=?5",
            params![expected.engine.to_string(), expected.failures, i64::try_from(expected.next_ms)?, i64::try_from(expected.started_ms)?, expected.suppressed],
        )? == 1)
    }

    /// True while a source failure or in-use backoff window has not elapsed yet
    /// (subject to the wall-clock rollback guard). Replaces the old permanent
    /// `source_failure_blocked` stop. A damaged `source_backoff:` row never
    /// prevents worker startup (Decision 194).
    pub fn source_failure_waiting(&self, project: ProjectBinding, now_ms: u64) -> Result<bool> {
        if let Some((backoff, next_ms, _)) = read_source_backoff(&self.connection, project)
            .ok()
            .flatten()
        {
            let cap = backoff.kind.cap_ms();
            return Ok(next_ms > now_ms && next_ms <= now_ms.saturating_add(cap));
        }
        let next_ms: Option<i64> = self
            .connection
            .query_row(
                "SELECT next_ms FROM service_recovery_budget WHERE scope=?1",
                [format!("source:{project}")],
                |r| r.get(0),
            )
            .optional()?;
        Ok(next_ms.is_some_and(|next| {
            let next = u64::try_from(next).unwrap_or(0);
            next > now_ms && next <= now_ms.saturating_add(FAILURE_MAX_INTERVAL_MS)
        }))
    }

    pub fn source_backoff(&self, project: ProjectBinding) -> Result<Option<(SourceBackoff, u64)>> {
        Ok(read_source_backoff(&self.connection, project)?
            .map(|(backoff, next_ms, _)| (backoff, next_ms)))
    }

    pub fn source_failure_blocked(&self, project: ProjectBinding) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM service_recovery_budget WHERE scope=?1 AND failures>=3)",
            [format!("source:{project}")],
            |r| r.get(0),
        )?)
    }
    pub fn has_recovery_waits(&self) -> Result<bool> {
        Ok(self.connection.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM service_job_recovery r JOIN service_jobs j ON j.id=r.job JOIN projects p ON p.binding=j.project WHERE r.waiting=1 AND j.state='pending' AND p.registered=1 AND (p.paused=0 OR {}))", super::jobs::RUN_WHILE_PAUSED),
            [],
            |r| r.get(0),
        )?)
    }
    pub fn recovery_budget(&self, scope: &str, engine: Sha256Digest) -> Result<RecoveryBudget> {
        Self::read_recovery_budget(&self.connection, scope, engine)
    }

    fn read_recovery_budget(
        connection: &rusqlite::Connection,
        scope: &str,
        engine: Sha256Digest,
    ) -> Result<RecoveryBudget> {
        scope_valid(scope)?;
        let row:Option<(String,u32,i64,bool)>=connection.query_row(
            "SELECT engine,failures,next_ms,suppressed FROM service_recovery_budget WHERE scope=?1",[scope],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
        Ok(match row {
            Some((saved, failures, next_ms, suppressed)) => RecoveryBudget {
                failures: if saved == engine.to_string() {
                    failures
                } else {
                    0
                },
                next_ms: if saved == engine.to_string() {
                    u64::try_from(next_ms)?
                } else {
                    0
                },
                suppressed,
            },
            None => RecoveryBudget::default(),
        })
    }
    pub fn recovery_failed(
        &mut self,
        scope: &str,
        engine: Sha256Digest,
        now: u64,
    ) -> Result<RecoveryBudget> {
        scope_valid(scope)?;
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "recovery_failed",
        )?;
        tx.execute("INSERT INTO service_recovery_budget VALUES(?1,?2,1,?3,?4,0) ON CONFLICT(scope) DO UPDATE SET failures=CASE WHEN engine=excluded.engine THEN min(failures+1,3) ELSE 1 END,started_ms=CASE WHEN scope='helper' AND engine<>excluded.engine THEN excluded.started_ms ELSE started_ms END,engine=excluded.engine,next_ms=excluded.next_ms WHERE scope<>'helper' OR suppressed=0",params![scope,engine.to_string(),i64::try_from(now.saturating_add(9000))?,i64::try_from(now)?])?;
        let attempts: u32 = tx.query_row(
            "SELECT failures FROM service_recovery_budget WHERE scope=?1",
            [scope],
            |r| r.get(0),
        )?;
        tx.execute(
            "UPDATE service_recovery_budget SET next_ms=?1 WHERE scope=?2 AND (scope<>'helper' OR suppressed=0)",
            params![
                i64::try_from(now.saturating_add(delay(scope, attempts)))?,
                scope
            ],
        )?;
        // Read the exact charge before commit. After commit a second open
        // or read can be busy even though the count was already persisted.
        let saved = Self::read_recovery_budget(&tx, scope, engine)?;
        tx.commit()?;
        Ok(saved)
    }
    pub fn reset_recovery_budget(&mut self, scope: &str) -> Result<()> {
        scope_valid(scope)?;
        self.connection.execute(
            "DELETE FROM service_recovery_budget WHERE scope=?1",
            [scope],
        )?;
        Ok(())
    }
    pub fn suppress_helper_recovery(&mut self, engine: Sha256Digest) -> Result<()> {
        self.connection.execute("INSERT INTO service_recovery_budget VALUES('helper',?1,0,0,0,1) ON CONFLICT(scope) DO UPDATE SET suppressed=1",[engine.to_string()])?;
        Ok(())
    }
    /// Charge one failed read of a committed scan to the folder's work budget.
    /// Returns when to read again, or `None` once that budget is used up. These
    /// charges have a row of their own, so settling the scan clears exactly them.
    pub fn defer_committed_scan(
        &mut self,
        lease: &crate::service::ProjectLease,
        now: u64,
    ) -> Result<Option<u64>> {
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "defer_committed_scan",
        )?;
        super::jobs::worker_epoch(&tx, &self.root, lease)?;
        let project = lease.identity().0;
        let (work, scan) = (format!("work:{project}"), format!("scan:{project}"));
        let failures: u32 = tx.query_row(
            "SELECT coalesce(sum(failures),0) FROM service_recovery_budget WHERE scope IN(?1,?2)",
            [&work, &scan],
            |row| row.get(0),
        )?;
        if failures >= 2 {
            return Ok(None);
        }
        tx.execute("INSERT INTO service_recovery_budget VALUES(?1,'work',1,0,?2,0) ON CONFLICT(scope) DO UPDATE SET failures=min(failures+1,3)",params![scan,i64::try_from(now)?])?;
        tx.commit()?;
        Ok(Some(now.saturating_add(delay(&work, failures + 1))))
    }
    /// Keep an automatic source check pending until `next_ms`, when its
    /// folder's startup delay after a service start has passed. The wait is no
    /// failure: it charges no failure budget, gives back the attempt its claim
    /// took, and status reports no recovery for it. The supervisor's recovery
    /// check makes the job eligible again at `next_ms`. A recovery row the job
    /// already had keeps its reason and condition.
    pub fn defer_startup_check(
        &mut self,
        lease: &crate::service::ProjectLease,
        id: Sha256Digest,
        next_ms: u64,
        now: u64,
    ) -> Result<()> {
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "defer_startup_check",
        )?;
        let epoch = super::jobs::worker_epoch(&tx, &self.root, lease)?;
        let job = super::jobs::record(&tx, id)?;
        ensure!(
            job.project == lease.identity().0
                && job.fencing_generation == epoch
                && job.state == JobState::Running,
            "stale startup check owner"
        );
        ensure!(
            matches!(job.kind, JobKind::Index | JobKind::Reconcile),
            "only a source check waits for the service start"
        );
        let condition = serde_json::to_vec(&RecoveryCondition::Delay)?;
        tx.execute("INSERT INTO service_job_recovery VALUES(?1,?2,?3,1,?4,?5) ON CONFLICT(job) DO UPDATE SET waiting=1,next_ms=excluded.next_ms",
            params![id.to_string(),STARTUP_CHECK,condition,i64::try_from(next_ms)?,i64::try_from(now)?])?;
        tx.execute(
            "UPDATE service_jobs SET state='pending',outcome=NULL,attempts=max(attempts-1,0) WHERE id=?1",
            [id.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }
    /// Keep the exact accepted job pending; a missing receipt is never recreated.
    pub fn defer_job_failure(
        &mut self,
        lease: &crate::service::ProjectLease,
        id: Sha256Digest,
        code: &str,
        condition: &RecoveryCondition,
        now: u64,
    ) -> Result<bool> {
        let recognized = matches!(
            code,
            "work_stalled"
                | "source_unavailable"
                | "semantic_contention_retry_exhausted"
                | "current_database_admission_busy"
                | "quota_ledger_busy"
                | "physical_storage_headroom"
                | "filesystem_storage_full"
                | "sqlite_storage_full"
                | "storage_quota_root"
                | "storage_quota_collection"
                | "storage_quota_reservation"
        );
        if !recognized {
            return Ok(false);
        }
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "defer_job_failure",
        )?;
        let epoch = super::jobs::worker_epoch(&tx, &self.root, lease)?;
        let job = super::jobs::record(&tx, id)?;
        ensure!(
            job.project == lease.identity().0
                && job.fencing_generation == epoch
                && job.state == JobState::Running,
            "stale recovery owner"
        );
        let config_work = (job.kind == JobKind::Configure)
            .then(|| super::configuration::work(&tx, id))
            .transpose()?
            .flatten();
        let is_apply_source_policy = config_work.as_ref().is_some_and(|w| {
            matches!(
                w.request.configuration,
                airk_core::service_configuration::ProjectConfiguration::ApplySourcePolicy { .. }
            )
        });
        let limit = if code == "work_stalled" && !is_apply_source_policy {
            2
        } else {
            3
        };
        let safe = matches!(
            job.kind,
            JobKind::Index | JobKind::Reconcile | JobKind::Recover
        ) || (job.kind == JobKind::Configure
            && (config_work.as_ref().is_some_and(|w| w.request.prepare)
                || (is_apply_source_policy
                    && matches!(
                        code,
                        "work_stalled" | "current_database_admission_busy" | "source_unavailable"
                    ))));
        let canceled:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM service_job_cancellation WHERE job=?1) OR NOT EXISTS(SELECT 1 FROM projects WHERE binding=?2 AND registered=1)",params![id.to_string(),job.project.to_string()],|r|r.get(0))?;
        if !safe || canceled || job.attempts >= limit {
            return Ok(false);
        }
        // Retrying an accepted exclusion charges only its own attempts (up to
        // three in all). It does not share the folder's scan recovery budget.
        if !is_apply_source_policy {
            // Source edits can create new jobs; they cannot replenish a failure budget.
            let scope = format!("work:{}", job.project);
            let failures: u32 = tx.query_row(
                "SELECT coalesce((SELECT failures FROM service_recovery_budget WHERE scope=?1),0)",
                [&scope],
                |r| r.get(0),
            )?;
            if failures >= limit - 1 {
                return Ok(false);
            }
            tx.execute("INSERT INTO service_recovery_budget VALUES(?1,'work',1,0,?2,0) ON CONFLICT(scope) DO UPDATE SET failures=min(failures+1,3)",params![scope,i64::try_from(now)?])?;
        }
        let bytes = serde_json::to_vec(condition)?;
        ensure!(bytes.len() <= 1024, "recovery condition exceeds bound");
        tx.execute("INSERT INTO service_job_recovery VALUES(?1,?2,?3,1,?4,?5) ON CONFLICT(job) DO UPDATE SET reason=excluded.reason,condition=excluded.condition,waiting=1,next_ms=excluded.next_ms",params![id.to_string(),code,bytes,i64::try_from(now.saturating_add(delay(&id.to_string(),job.attempts)))?,i64::try_from(now)?])?;
        tx.execute(
            "UPDATE service_jobs SET state='pending',outcome=NULL WHERE id=?1",
            [id.to_string()],
        )?;
        tx.commit()?;
        Ok(true)
    }
    /// A source check before an admitted rebuild of a repaired selection did
    /// no capture work. Keep the same job and return its claim without reading
    /// or changing either failure budget.
    pub fn wait_for_recovered_rebuild_source(
        &mut self,
        lease: &crate::service::ProjectLease,
        id: Sha256Digest,
        now: u64,
    ) -> Result<bool> {
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "wait_for_recovered_rebuild_source",
        )?;
        let epoch = super::jobs::worker_epoch(&tx, &self.root, lease)?;
        let job = super::jobs::record(&tx, id)?;
        ensure!(
            job.project == lease.identity().0
                && job.fencing_generation == epoch
                && job.state == JobState::Running
                && matches!(job.kind, JobKind::Rebuild | JobKind::Repair),
            "stale recovered rebuild owner"
        );
        let canceled: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM service_job_cancellation WHERE job=?1)
             OR NOT EXISTS(SELECT 1 FROM projects WHERE binding=?2 AND registered=1)",
            params![id.to_string(), job.project.to_string()],
            |row| row.get(0),
        )?;
        if canceled {
            return Ok(false);
        }
        let condition = serde_json::to_vec(&RecoveryCondition::Source)?;
        tx.execute(
            "INSERT INTO service_job_recovery VALUES(?1,'source_unavailable',?2,1,?3,?4)
             ON CONFLICT(job) DO UPDATE SET reason=excluded.reason,condition=excluded.condition,waiting=1,next_ms=excluded.next_ms",
            params![id.to_string(), condition, i64::try_from(now.saturating_add(30_000))?, i64::try_from(now)?],
        )?;
        tx.execute(
            "UPDATE service_jobs SET state='pending',outcome=NULL,attempts=max(attempts-1,0) WHERE id=?1",
            [id.to_string()],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn waiting_recoveries(&self, now: u64) -> Result<Vec<WaitingRecovery>> {
        let mut stmt = self.connection.prepare(&format!(
            "SELECT r.job,j.project,r.condition FROM service_job_recovery r JOIN service_jobs j ON j.id=r.job JOIN projects p ON p.binding=j.project WHERE r.waiting=1 AND r.next_ms<=?1 AND j.state='pending' AND p.registered=1 AND (p.paused=0 OR {}) ORDER BY r.next_ms,r.job LIMIT 8",
            super::jobs::RUN_WHILE_PAUSED
        ))?;
        let rows = stmt.query_map([i64::try_from(now)?], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (job, project, bytes) = row?;
            ensure!(bytes.len() <= 1024, "recovery condition exceeds bound");
            Ok(WaitingRecovery {
                job: job.parse()?,
                project: project.parse()?,
                condition: serde_json::from_slice(&bytes)?,
            })
        })
        .collect()
    }
    pub fn check_recovery(&mut self, id: Sha256Digest, ready: bool, now: u64) -> Result<()> {
        self.connection.execute(
            &format!(
                "UPDATE service_job_recovery SET waiting=?1,next_ms=?2 WHERE job=?3 AND EXISTS(SELECT 1 FROM service_jobs j JOIN projects p ON p.binding=j.project WHERE j.id=?3 AND j.state='pending' AND p.registered=1 AND (p.paused=0 OR {}) AND NOT EXISTS(SELECT 1 FROM service_job_cancellation WHERE job=j.id))",
                super::jobs::RUN_WHILE_PAUSED
            ),
            params![!ready, i64::try_from(now.saturating_add(30_000))?, id.to_string()],
        )?;
        Ok(())
    }
    pub fn recovery_observations(
        &self,
        project: ProjectBinding,
    ) -> Result<Vec<RecoveryObservation>> {
        let mut result = Vec::new();
        let mut stmt=self.connection.prepare("SELECT scope,failures,next_ms,started_ms,suppressed,engine FROM service_recovery_budget WHERE scope IN(?1,'helper','source:'||?1) ORDER BY scope LIMIT 3")?;
        for row in stmt.query_map([project.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u32>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, bool>(4)?,
                r.get::<_, String>(5)?,
            ))
        })? {
            let (scope, attempts, next, started, stopped, reason) = row?;
            let (job, next_check_unix_ms) = if scope.starts_with("source:") {
                let job = self.connection.query_row("SELECT id FROM service_jobs WHERE project=?1 AND state='failed' AND kind IN('index','reconcile','recover','rebuild') ORDER BY seq DESC LIMIT 1",
                    [project.to_string()],|r|r.get::<_,String>(0)).optional()?.map(|id|id.parse()).transpose()?;
                let backoff_next = read_source_backoff(&self.connection, project)
                    .ok()
                    .flatten()
                    .map(|(_, next_ms, _)| next_ms);
                (job, backoff_next.unwrap_or(u64::try_from(next)?))
            } else {
                (None, u64::try_from(next)?)
            };
            result.push(RecoveryObservation {
                reason: if scope.starts_with("source:") {
                    &reason
                } else if scope == "helper" {
                    "helper_unavailable"
                } else {
                    "worker_unavailable"
                }
                .into(),
                state: if stopped {
                    "stopped"
                } else if (scope == "helper" || scope.starts_with("source:")) && attempts >= 3 {
                    "waiting"
                } else if attempts >= 3 {
                    "needs_attention"
                } else {
                    "retrying"
                }
                .into(),
                attempts,
                limit: 3,
                next_check_unix_ms,
                started_unix_ms: u64::try_from(started)?,
                job,
            });
        }
        let mut stmt=self.connection.prepare("SELECT r.reason,r.waiting,r.next_ms,r.started_ms,j.id FROM service_job_recovery r JOIN service_jobs j ON j.id=r.job WHERE j.project=?1 AND r.reason<>?2 AND NOT EXISTS(SELECT 1 FROM service_jobs newer WHERE newer.project=j.project AND newer.seq>j.seq AND newer.state='succeeded' AND newer.kind IN('index','reconcile','recover','rebuild','repair') AND json_type(CAST(newer.outcome AS TEXT),'$.revision')<>'null') ORDER BY j.seq DESC LIMIT 1")?;
        for row in stmt.query_map(params![project.to_string(), STARTUP_CHECK], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })? {
            let (reason, waiting, next, started, id) = row?;
            let job = super::jobs::record(&self.connection, id.parse()?)?;
            let state = match job.outcome {
                Some(JobOutcome::Succeeded { .. }) => "recovered",
                Some(JobOutcome::Canceled) => "canceled",
                Some(JobOutcome::Failed { .. }) => "needs_attention",
                None if waiting => "waiting",
                None => "retrying",
            };
            result.push(RecoveryObservation {
                limit: if reason == "work_stalled"
                    && job.work != Some(airk_core::service_progress::JobWork::ApplyingExclusion)
                {
                    2
                } else {
                    3
                },
                reason,
                state: state.into(),
                attempts: job.attempts,
                next_check_unix_ms: u64::try_from(next)?,
                started_unix_ms: u64::try_from(started)?,
                job: Some(job.id),
            });
        }
        Ok(result)
    }
}

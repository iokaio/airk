// SPDX-License-Identifier: Apache-2.0
//! Low-priority same-job physical audit continuations. Metadata is not authority.
use super::{MAX_STATE, jobs};
use crate::{
    current::{CurrentRead, CurrentToken, audit_witness::AuditInputWitness},
    service::{
        ProjectLease,
        collection::integrity::LexicalAuditArm,
        registry::{AuditDrainProof, ServiceRegistry},
    },
};
use airk_core::{
    catalog_source_change::{BlockingJob, SourceChangeBusy},
    identity::{Sha256Digest, framed_digest},
    index_catalog::IndexId,
    service::{JobKind, JobState, ProjectBinding},
};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
const TURN_DELAY_MS: u64 = 1000;
const AUDIT_PERIOD_MS: u64 = 86_400_000;
/// How long a preview/review suspends new automatic integrity checks for a folder.
/// An abandoned review never suspends automatic checks for good.
pub const REVIEW_AUDIT_SUSPEND_MS: u64 = 120_000;
/// Short suspension window while a running automatic check stops and apply commits.
pub const APPLY_SUSPEND_MS: u64 = 15_000;
type SavedAuditInputs = (Option<Vec<u8>>, Option<Vec<u8>>, i64);

/// How a folder-change check handles active jobs for the target folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderChangeWorkMode {
    /// Preview only: automatic checks (waiting or running) do not block and are not canceled.
    Preview,
    /// Fence preparation: waiting automatic checks do not block; running automatic checks block.
    PrepareFence,
    /// Actual commit: waiting automatic checks are canceled in this transaction; running ones block.
    Apply,
}

/// Result of preempting any running automatic check before a fenced folder change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomaticAuditPreempt {
    Ready {
        project: Option<ProjectBinding>,
    },
    Stopping {
        project: ProjectBinding,
        job: Sha256Digest,
    },
}

/// Live state observed while waiting for a yielding automatic check to stop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YieldAuditObservation {
    Settled,
    StillRunning,
    Blocked(SourceChangeBusy),
}

fn next_audit_due(
    observation: &crate::service::collection::integrity::verify::RetainedAuditObservation,
) -> u64 {
    let mut oldest = observation
        .lexical_unix_ms
        .min(observation.source_first_unix_ms);
    for observed in [
        observation.scalars.first_observed_unix_ms,
        observation.native_facts.first_observed_unix_ms,
        observation.native_edges.first_observed_unix_ms,
        observation.read_ranges.first_observed_unix_ms,
        observation.imported.first_observed_unix_ms,
        observation.analysis_first_unix_ms,
        observation.recent_unix_ms,
    ]
    .into_iter()
    .flatten()
    {
        oldest = oldest.min(observed);
    }
    oldest.saturating_add(AUDIT_PERIOD_MS)
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u32,
    head: CurrentToken,
    allowance: u64,
    /// Bounded timestamp until which automatic checks wait for a folder change
    /// under review or being applied. Never disables automatic checks permanently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    suspend_until_ms: Option<u64>,
    /// Exact running automatic check asked to yield for a folder change
    /// (distinct from an explicit user Stop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    yield_job: Option<Sha256Digest>,
}

fn decode_intent(bytes: &[u8]) -> Result<Intent> {
    ensure!(bytes.len() <= MAX_STATE, "audit intent exceeds bound");
    let intent: Intent = serde_json::from_slice(bytes)?;
    ensure!(
        intent.version == 1 && (1..=(512 << 20)).contains(&intent.allowance),
        "invalid automatic audit intent"
    );
    Ok(intent)
}

/// Typed guard for selection and claim of an already-queued automatic Verify job
/// (Decision 194 / S1). Leaves damaged intent bytes untouched and returns false
/// so only the damaged folder's automatic check is refused.
pub(in crate::service::registry) fn queued_automatic_audit_intent_valid(
    connection: &Connection,
    job: Sha256Digest,
) -> Result<bool> {
    let row: Option<(String, Option<Vec<u8>>)> = connection
        .query_row(
            "SELECT project, substr(intent, 1, ?2) FROM service_background_audit WHERE job=?1 AND manual=0",
            params![job.to_string(), i64::try_from(MAX_STATE + 1)?],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((project, Some(bytes))) = row else {
        return Ok(true);
    };
    if let Err(error) = decode_intent(&bytes) {
        static LOGGED_DAMAGED_AUDIT_JOBS: std::sync::OnceLock<
            std::sync::Mutex<std::collections::HashSet<Sha256Digest>>,
        > = std::sync::OnceLock::new();
        let first = LOGGED_DAMAGED_AUDIT_JOBS
            .get_or_init(Default::default)
            .lock()
            .map(|mut set| set.len() < 256 && set.insert(job))
            .unwrap_or(true);
        if first {
            eprintln!(
                "airk: refusing claim of queued automatic audit with damaged intent for {project} (job {job}): {error}"
            );
        }
        return Ok(false);
    }
    Ok(true)
}

fn encode_intent(intent: &Intent) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(intent)?;
    ensure!(bytes.len() <= MAX_STATE, "audit intent exceeds bound");
    Ok(bytes)
}

fn active_suspension(
    saved_intent: Option<&[u8]>,
    saved_next_ms: i64,
    now_ms: u64,
) -> Result<Option<u64>> {
    if let Some(bytes) = saved_intent {
        let intent = decode_intent(bytes)?;
        return Ok(intent.suspend_until_ms.filter(|until| *until > now_ms));
    }
    if saved_next_ms < i64::MAX
        && let Ok(next) = u64::try_from(saved_next_ms)
        && next > now_ms
    {
        return Ok(Some(next));
    }
    Ok(None)
}

fn active_yield_job(
    saved_intent: Option<&[u8]>,
    saved_job: Option<&str>,
    saved_manual: bool,
) -> Result<Option<Sha256Digest>> {
    if saved_manual {
        return Ok(None);
    }
    let (Some(bytes), Some(job)) = (saved_intent, saved_job) else {
        return Ok(None);
    };
    let intent = decode_intent(bytes)?;
    let job_id: Sha256Digest = job.parse()?;
    Ok(intent.yield_job.filter(|yielding| *yielding == job_id))
}

fn load_active_jobs(
    connection: &Connection,
    project: ProjectBinding,
) -> Result<(Vec<Sha256Digest>, Vec<BlockingJob>, Vec<BlockingJob>)> {
    let mut statement = connection.prepare(
        "SELECT j.id, j.kind, j.state,
                EXISTS(
                    SELECT 1 FROM service_background_audit a
                    WHERE a.project = j.project AND a.job = j.id AND a.manual = 0
                )
         FROM service_jobs j
         WHERE j.project = ?1 AND j.state IN ('pending', 'running')
         ORDER BY j.seq",
    )?;
    let rows = statement
        .query_map([project.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut automatic_waiting = Vec::new();
    let mut automatic_running = Vec::new();
    let mut blocking = Vec::new();
    for (id, kind, state, is_automatic) in rows {
        let id: Sha256Digest = id.parse()?;
        let kind: JobKind = serde_json::from_value(kind.into())?;
        let state: JobState = serde_json::from_value(state.into())?;
        let (work, can_stop, _) = crate::service::registry::jobs::classify_job_in(
            connection, id, project, kind, state, 0,
        )?;
        if kind == JobKind::Verify && is_automatic {
            match state {
                JobState::Pending => automatic_waiting.push(id),
                JobState::Running => automatic_running.push(BlockingJob {
                    id,
                    kind,
                    state,
                    automatic: true,
                    work: Some(work),
                    can_stop: Some(can_stop),
                }),
                _ => {}
            }
        } else {
            blocking.push(BlockingJob {
                id,
                kind,
                state,
                automatic: false,
                work: Some(work),
                can_stop: Some(can_stop),
            });
        }
    }
    Ok((automatic_waiting, automatic_running, blocking))
}

fn busy_from_jobs(
    index_id: IndexId,
    mut jobs: Vec<BlockingJob>,
    automatic_check_stop_timed_out: bool,
) -> SourceChangeBusy {
    let mut pending_jobs = 0u32;
    let mut running_jobs = 0u32;
    for job in &jobs {
        match job.state {
            JobState::Pending => pending_jobs = pending_jobs.saturating_add(1),
            JobState::Running => running_jobs = running_jobs.saturating_add(1),
            _ => {}
        }
    }
    let jobs_truncated = jobs.len() > SourceChangeBusy::MAX_JOBS;
    jobs.truncate(SourceChangeBusy::MAX_JOBS);
    SourceChangeBusy {
        index_id,
        pending_jobs,
        running_jobs,
        jobs,
        jobs_truncated,
        automatic_check_stop_timed_out,
    }
}

/// Suspend automatic checks for `project` until `now_ms + duration_ms`.
/// Handles folders with an intent, with `intent IS NULL` (not user-stopped),
/// and folders with no audit row yet. Never re-enables a user-stopped cohort.
pub(crate) fn suspend_in(
    connection: &Connection,
    project: ProjectBinding,
    now_ms: u64,
    duration_ms: u64,
) -> Result<()> {
    let until = now_ms
        .saturating_add(duration_ms)
        .min((i64::MAX - 1) as u64);
    let until_sql = i64::try_from(until)?;
    let key = project.to_string();
    let row: Option<(Option<Vec<u8>>, i64)> = connection
        .query_row(
            "SELECT intent, next_ms FROM service_background_audit WHERE project=?1",
            [&key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match row {
        None => {
            connection.execute(
                "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
                 VALUES(?1,0,0,NULL,0,0,NULL,NULL,NULL,?2)",
                params![key, until_sql],
            )?;
        }
        Some((_, i64::MAX)) => {
            // Explicitly stopped by the user; leave untouched.
        }
        Some((Some(bytes), _)) => {
            let mut intent = decode_intent(&bytes)?;
            let next_until = intent.suspend_until_ms.unwrap_or(0).max(until);
            if intent.suspend_until_ms != Some(next_until) {
                intent.suspend_until_ms = Some(next_until);
                let encoded = encode_intent(&intent)?;
                connection.execute(
                    "UPDATE service_background_audit SET intent=?1,revision=revision+1 WHERE project=?2",
                    params![encoded, key],
                )?;
            }
        }
        Some((None, next_ms)) => {
            if next_ms < until_sql {
                connection.execute(
                    "UPDATE service_background_audit SET next_ms=?1,revision=revision+1
                     WHERE project=?2 AND intent IS NULL AND next_ms<9223372036854775807",
                    params![until_sql, key],
                )?;
            }
        }
    }
    Ok(())
}

/// Clear temporary review/apply suspensions across every healthy project on
/// service startup so a crash or restart never leaves an automatic check
/// suspended. User-stopped cohorts (`next_ms == i64::MAX`) are never touched.
/// Damaged or undecodable schedule rows are isolated without rewriting their
/// bytes and returned for diagnostics so one bad row never blocks startup.
pub(crate) fn clear_all_suspensions(
    connection: &Connection,
    now_ms: u64,
) -> Result<Vec<(String, String)>> {
    let projects: Vec<String> = {
        let mut statement = connection.prepare(
            "SELECT project FROM service_background_audit WHERE next_ms<9223372036854775807",
        )?;
        statement
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut damaged = Vec::new();
    for key in projects {
        let project = match key.parse::<ProjectBinding>() {
            Ok(project) => project,
            Err(error) => {
                damaged.push((key, error.to_string()));
                continue;
            }
        };
        if let Err(error) = clear_suspension_in(connection, project, now_ms) {
            damaged.push((key, error.to_string()));
        }
    }
    Ok(damaged)
}

/// Clear a temporary review/apply suspension without altering a user Stop.
pub(crate) fn clear_suspension_in(
    connection: &Connection,
    project: ProjectBinding,
    now_ms: u64,
) -> Result<()> {
    let key = project.to_string();
    let row: Option<(Option<Vec<u8>>, i64)> = connection
        .query_row(
            "SELECT intent, next_ms FROM service_background_audit WHERE project=?1",
            [&key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match row {
        Some((Some(bytes), _)) => {
            let mut intent = decode_intent(&bytes)?;
            if intent.suspend_until_ms.take().is_some() {
                let encoded = encode_intent(&intent)?;
                connection.execute(
                    "UPDATE service_background_audit SET intent=?1,revision=revision+1 WHERE project=?2",
                    params![encoded, key],
                )?;
            }
        }
        Some((None, next_ms)) if next_ms < i64::MAX => {
            let now_sql = i64::try_from(now_ms)?;
            if next_ms > now_sql {
                connection.execute(
                    "UPDATE service_background_audit SET next_ms=?1,revision=revision+1
                     WHERE project=?2 AND intent IS NULL AND next_ms<9223372036854775807",
                    params![now_sql, key],
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn mark_yield_in(
    connection: &Connection,
    project: ProjectBinding,
    job: Sha256Digest,
    now_ms: u64,
    suspend_ms: u64,
) -> Result<bool> {
    let key = project.to_string();
    let job_key = job.to_string();
    let row: Option<(Option<Vec<u8>>, i64)> = connection
        .query_row(
            "SELECT intent, next_ms FROM service_background_audit
             WHERE project=?1 AND job=?2 AND manual=0 AND next_ms<9223372036854775807",
            params![&key, &job_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((Some(bytes), _)) = row else {
        return Ok(false);
    };
    let until = now_ms.saturating_add(suspend_ms).min((i64::MAX - 1) as u64);
    let mut intent = decode_intent(&bytes)?;
    intent.yield_job = Some(job);
    intent.suspend_until_ms = Some(intent.suspend_until_ms.unwrap_or(0).max(until));
    let encoded = encode_intent(&intent)?;
    let updated = connection.execute(
        "UPDATE service_background_audit SET intent=?1,revision=revision+1
         WHERE project=?2 AND job=?3 AND manual=0 AND next_ms<9223372036854775807",
        params![encoded, &key, &job_key],
    )?;
    if updated != 1 {
        return Ok(false);
    }
    connection.execute(
        "INSERT OR IGNORE INTO service_job_cancellation(job) VALUES(?1)",
        [&job_key],
    )?;
    Ok(true)
}

fn cancel_waiting_in(
    connection: &Connection,
    project: ProjectBinding,
    job: Sha256Digest,
    now_ms: u64,
) -> Result<()> {
    let key = project.to_string();
    let job_key = job.to_string();
    let outcome = serde_json::to_vec(&airk_core::service::JobOutcome::Canceled)?;
    let canceled = connection.execute(
        "UPDATE service_jobs SET state='canceled',outcome=?1 WHERE id=?2 AND project=?3 AND state='pending'",
        params![outcome, &job_key, &key],
    )?;
    ensure!(canceled == 1, "waiting automatic check state changed");
    let intent_bytes: Option<Vec<u8>> = connection
        .query_row(
            "SELECT intent FROM service_background_audit WHERE project=?1 AND job=?2 AND manual=0",
            params![&key, &job_key],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let updated_intent = intent_bytes
        .map(|bytes| {
            let mut intent = decode_intent(&bytes)?;
            if intent.yield_job == Some(job) {
                intent.yield_job = None;
            }
            intent.suspend_until_ms = None;
            encode_intent(&intent)
        })
        .transpose()?;
    connection.execute(
        "UPDATE service_background_audit
         SET job=NULL,parked=0,manual=0,intent=coalesce(?1,intent),revision=revision+1
         WHERE project=?2 AND job=?3 AND manual=0",
        params![updated_intent, &key, &job_key],
    )?;
    super::super::super::maintenance::job_completed(connection, job, now_ms, None)?;
    Ok(())
}

/// Canonical folder-change active-job rule shared by `ChangeIndexPolicy`,
/// `BeginIndexSourceChange`, and `resume_policy_job_in`. `refresh` is a waiting
/// refresh that belongs to the change at hand and does not count as other work.
pub(crate) fn check_or_yield_folder_change_jobs(
    connection: &Connection,
    index_id: IndexId,
    project: ProjectBinding,
    refresh: Option<Sha256Digest>,
    mode: FolderChangeWorkMode,
    now_ms: u64,
) -> Result<()> {
    let (automatic_waiting, automatic_running, mut blocking) =
        load_active_jobs(connection, project)?;
    blocking.retain(|job| Some(job.id) != refresh);
    if !blocking.is_empty() {
        return Err(busy_from_jobs(index_id, blocking, false).into());
    }
    if !automatic_running.is_empty() && mode != FolderChangeWorkMode::Preview {
        return Err(busy_from_jobs(index_id, automatic_running, false).into());
    }
    if mode == FolderChangeWorkMode::Apply {
        for job_id in automatic_waiting {
            cancel_waiting_in(connection, project, job_id, now_ms)?;
        }
        clear_suspension_in(connection, project, now_ms)?;
    }
    Ok(())
}
struct LexicalArmState {
    intent: Option<Vec<u8>>,
    next_ms: i64,
    busy: bool,
    eligible: bool,
    paused: bool,
}

/// Minted only for the actual fenced running cohort; serialized rows are inert.
#[derive(Debug)]
pub struct AutomaticAuditContext {
    job: Sha256Digest,
    campaign: u64,
    epoch: u64,
    manual: bool,
}
impl AutomaticAuditContext {
    pub fn job(&self) -> Sha256Digest {
        self.job
    }
    pub fn campaign(&self) -> u64 {
        self.campaign
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn manual(&self) -> bool {
        self.manual
    }
    pub fn progress_key(&self) -> Sha256Digest {
        framed_digest(
            b"automatic-audit-progress/1",
            &[self.job.as_bytes(), &self.campaign.to_le_bytes()],
        )
    }
}
fn stop_verify_cohort(
    connection: &Connection,
    record: &airk_core::service::JobRecord,
) -> Result<()> {
    connection.execute("UPDATE service_jobs SET state='canceled',outcome=?1 WHERE state='pending' AND id IN(SELECT job FROM service_background_audit WHERE project=?2 AND job<>?3 AND manual=0)", params![serde_json::to_vec(&airk_core::service::JobOutcome::Canceled)?,record.project.to_string(),record.id.to_string()])?;
    connection.execute("INSERT OR IGNORE INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms) VALUES(?1,0,0,NULL,0,0,NULL,NULL,NULL,9223372036854775807)", [record.project.to_string()])?;
    // Stop never cancels or detaches another explicitly promoted manual request.
    // A pending automatic turn is already drained and may be canceled safely.
    connection.execute("UPDATE service_background_audit SET revision=revision+1,intent=NULL,blocked=NULL,next_ms=9223372036854775807,parked=CASE WHEN manual=1 AND job<>?1 THEN parked ELSE 0 END,manual=CASE WHEN (manual=1 AND job<>?1) OR (job=?1 AND ?3) THEN manual ELSE 0 END,job=CASE WHEN (manual=1 AND job<>?1) OR (job=?1 AND ?3) THEN job ELSE NULL END WHERE project=?2", params![record.id.to_string(),record.project.to_string(),record.state==JobState::Running])?;
    Ok(())
}

pub(crate) fn canceled(connection: &Connection, job: Sha256Digest) -> Result<()> {
    let record = jobs::record(connection, job)?;
    if record.kind == JobKind::Verify
        && matches!(record.state, JobState::Pending | JobState::Running)
    {
        stop_verify_cohort(connection, &record)?;
    }
    Ok(())
}

/// Only an explicit user continuation may re-enable a stopped cohort. Native
/// observations and unrelated publications cannot undo Stop.
pub(crate) fn resume(connection: &Connection, project: ProjectBinding) -> Result<()> {
    connection.execute("UPDATE service_background_audit SET revision=revision+1,next_ms=0,blocked=NULL,manual=0,job=NULL,parked=0 WHERE project=?1 AND next_ms=9223372036854775807 AND (job IS NULL OR EXISTS(SELECT 1 FROM service_jobs j WHERE j.id=job AND j.state IN('succeeded','failed','canceled')))", [project.to_string()])?;
    Ok(())
}

pub(crate) fn settle_terminal(connection: &Connection, project: ProjectBinding) -> Result<()> {
    let key = project.to_string();
    // A yielding automatic check that terminated keeps its intent and schedule.
    let yielding: Option<(String, Option<Vec<u8>>)> = connection
        .query_row(
            "SELECT a.job, a.intent FROM service_background_audit a
             JOIN service_jobs j ON j.id = a.job
             WHERE a.project=?1 AND a.manual=0 AND j.state IN ('failed','canceled')",
            [&key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((job_str, Some(bytes))) = yielding {
        let job_id: Sha256Digest = job_str.parse()?;
        let mut intent = decode_intent(&bytes)?;
        if intent.yield_job == Some(job_id) {
            intent.yield_job = None;
            intent.suspend_until_ms = None;
            let encoded = encode_intent(&intent)?;
            connection.execute(
                "UPDATE service_background_audit SET revision=revision+1,job=NULL,parked=0,manual=0,intent=?1 WHERE project=?2 AND job=?3",
                params![encoded, &key, &job_str],
            )?;
            return Ok(());
        }
    }
    connection.execute("UPDATE service_background_audit SET revision=revision+1,job=NULL,parked=0,manual=0 WHERE project=?1 AND EXISTS(SELECT 1 FROM service_jobs j WHERE j.id=job AND j.state='succeeded')", [&key])?;
    connection.execute("UPDATE service_background_audit SET revision=revision+1,job=NULL,parked=0,manual=0,intent=NULL,blocked=NULL,next_ms=9223372036854775807 WHERE project=?1 AND EXISTS(SELECT 1 FROM service_jobs j WHERE j.id=job AND j.state IN('failed','canceled'))", [&key])?;
    Ok(())
}

pub(crate) fn finished(
    connection: &Connection,
    job: Sha256Digest,
    succeeded: bool,
    now_ms: u64,
) -> Result<()> {
    let job_key = job.to_string();
    struct FinishedAuditRow {
        manual: bool,
        intent: Option<Vec<u8>>,
        coverage: Option<Vec<u8>>,
        next_ms: i64,
    }
    let row = connection
        .query_row(
            "SELECT manual, intent, coverage, next_ms FROM service_background_audit WHERE job=?1",
            [&job_key],
            |row| {
                Ok(FinishedAuditRow {
                    manual: row.get(0)?,
                    intent: row.get(1)?,
                    coverage: row.get(2)?,
                    next_ms: row.get(3)?,
                })
            },
        )
        .optional()?;
    if let Some(FinishedAuditRow {
        manual: false,
        intent: Some(intent_bytes),
        next_ms: saved_next_ms,
        ..
    }) = &row
    {
        let mut intent = decode_intent(intent_bytes)?;
        if intent.yield_job == Some(job) {
            // This exact automatic check yielded for a folder change (or finished/failed
            // on its own while yielding). Keep the cohort enabled and due instead of
            // stopping it permanently or pushing it out past the pending folder change.
            intent.yield_job = None;
            let encoded = encode_intent(&intent)?;
            let next = u64::try_from(*saved_next_ms)
                .ok()
                .filter(|ms| *ms < i64::MAX as u64)
                .unwrap_or(now_ms);
            connection.execute(
                "UPDATE service_background_audit SET job=NULL,parked=0,manual=0,intent=?1,next_ms=?2,revision=revision+1 WHERE job=?3",
                params![encoded, i64::try_from(next)?, &job_key],
            )?;
            return Ok(());
        }
    }
    if !succeeded {
        let record = jobs::record(connection, job)?;
        if record.kind == JobKind::Verify {
            // A manual failure/cancel without actual profile completion stops
            // the cohort too, even if it was not the accepted automatic job.
            stop_verify_cohort(connection, &record)?;
            return Ok(());
        }
    }
    let Some(FinishedAuditRow {
        intent: intent_bytes,
        coverage: bytes,
        ..
    }) = row
    else {
        return Ok(());
    };
    let enabled = intent_bytes.is_some();
    let next = if succeeded && enabled {
        bytes.map(|bytes| -> Result<u64> {
            ensure!(bytes.len() <= MAX_STATE, "audit coverage exceeds bound");
            let observed: crate::service::collection::integrity::verify::RetainedAuditObservation = serde_json::from_slice(&bytes)?;
            observed.validate()?;
            Ok(next_audit_due(&observed))
        }).transpose()?.unwrap_or(now_ms).max(now_ms.saturating_add(TURN_DELAY_MS))
    } else {
        i64::MAX as u64
    };
    connection.execute("UPDATE service_background_audit SET job=NULL,parked=0,manual=0,intent=CASE WHEN ?1 THEN intent ELSE NULL END,next_ms=?2,revision=revision+1 WHERE job=?3", params![succeeded,i64::try_from(next)?,&job_key])?;
    Ok(())
}

/// Invoked only inside actual job settlement after the owning registry validates
/// this exact sealed profile proof. No generic outcome or saved observation can
/// create this relation between manual work and the maintenance cohort.
pub(crate) fn finished_query(
    connection: &Connection,
    job: &airk_core::service::JobRecord,
    proof: &crate::service::collection::integrity::verify::QueryComponentAuditProof,
    now_ms: u64,
) -> Result<()> {
    let coverage = serde_json::to_vec(proof.observation())?;
    ensure!(coverage.len() <= MAX_STATE, "audit coverage exceeds bound");
    let project_key = job.project.to_string();
    struct ExistingAuditRow {
        intent: Option<Vec<u8>>,
        next_ms: i64,
        job: Option<String>,
        manual: bool,
    }
    let existing = connection
        .query_row(
            "SELECT intent, next_ms, job, manual FROM service_background_audit WHERE project=?1",
            [&project_key],
            |row| {
                Ok(ExistingAuditRow {
                    intent: row.get(0)?,
                    next_ms: row.get(1)?,
                    job: row.get(2)?,
                    manual: row.get(3)?,
                })
            },
        )
        .optional()?;
    let (suspend_until_ms, yield_job, yielded_this_job) = match existing.as_ref() {
        Some(row) => {
            let suspend = active_suspension(row.intent.as_deref(), row.next_ms, now_ms)?;
            let active_yield =
                active_yield_job(row.intent.as_deref(), row.job.as_deref(), row.manual)?;
            let yielded_this_job = active_yield == Some(job.id);
            let yielding = active_yield.filter(|id| *id != job.id);
            (suspend, yielding, yielded_this_job)
        }
        None => (None, None, false),
    };
    let intent = encode_intent(&Intent {
        version: 1,
        head: proof.observation().head,
        allowance: 512 << 20,
        suspend_until_ms,
        yield_job,
    })?;
    connection.execute("INSERT OR IGNORE INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms) VALUES(?1,0,0,NULL,0,0,NULL,NULL,NULL,0)", [&project_key])?;
    let due = if yielded_this_job {
        existing
            .as_ref()
            .and_then(|row| {
                u64::try_from(row.next_ms)
                    .ok()
                    .filter(|ms| *ms < i64::MAX as u64)
            })
            .unwrap_or(now_ms)
    } else {
        next_audit_due(proof.observation()).max(now_ms.saturating_add(TURN_DELAY_MS))
    };
    // An older parked automatic job remains accepted. Its next turn is deferred
    // to the real physical due date rather than orphaned or silently canceled.
    // Explicit Stop wins a race after the proof; explicit Resume has reset MAX.
    connection.execute("UPDATE service_background_audit SET revision=revision+1,coverage=?1,blocked=NULL,intent=CASE WHEN next_ms<9223372036854775807 THEN ?2 ELSE intent END,next_ms=CASE WHEN next_ms<9223372036854775807 THEN ?3 ELSE next_ms END,parked=CASE WHEN job=?4 THEN 0 ELSE parked END,manual=CASE WHEN job=?4 THEN 0 ELSE manual END,job=CASE WHEN job=?4 THEN NULL ELSE job END WHERE project=?5", params![coverage,intent,i64::try_from(due)?,job.id.to_string(),project_key])?;
    Ok(())
}
pub(crate) fn promote(connection: &Connection, job: Sha256Digest) -> Result<()> {
    let job_key = job.to_string();
    // If a folder change asked this exact automatic check to yield, promoting
    // it to a user-started check revokes the yield cancellation so the check
    // runs as requested and blocks folder changes.
    let yielding: Option<Option<Vec<u8>>> = connection
        .query_row(
            "SELECT intent FROM service_background_audit WHERE job=?1 AND manual=0",
            [&job_key],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(Some(bytes)) = yielding {
        let mut intent = decode_intent(&bytes)?;
        if intent.yield_job == Some(job) {
            intent.yield_job = None;
            let encoded = encode_intent(&intent)?;
            connection.execute(
                "UPDATE service_background_audit SET intent=?1 WHERE job=?2 AND manual=0",
                params![encoded, &job_key],
            )?;
            connection.execute(
                "DELETE FROM service_job_cancellation WHERE job=?1",
                [&job_key],
            )?;
        }
    }
    connection.execute("UPDATE service_background_audit SET manual=1,blocked=NULL,next_ms=0,revision=revision+1 WHERE job=?1 AND manual=0",[&job_key])?;
    Ok(())
}
pub(crate) fn recovered(
    connection: &Connection,
    project: ProjectBinding,
    epoch: u64,
    now_ms: u64,
) -> Result<()> {
    // Only genuinely interrupted execution gets a new progress namespace.
    let interrupted = connection.execute("UPDATE service_background_audit SET campaign=campaign+1,revision=revision+1,parked=0 WHERE project=?1 AND campaign<9223372036854775807 AND job IN(SELECT id FROM service_jobs WHERE state='running' AND epoch<>?2)",params![project.to_string(),i64::try_from(epoch)?])?;
    // Clear an in-flight apply suspension only when a running automatic check
    // was actually interrupted by worker loss. A fresh worker joining a live
    // running service preserves any active review/apply suspension.
    if interrupted > 0 {
        clear_suspension_in(connection, project, now_ms)?;
    }
    Ok(())
}
impl ServiceRegistry {
    pub(crate) fn root_path(&self) -> &std::path::Path {
        &self.root
    }

    /// Native query authority requires an enabled, runnable maintenance owner.
    /// Stored intent is inert metadata and must be bounded and well formed.
    pub(crate) fn private_query_maintenance_enabled(&self, lease: &ProjectLease) -> Result<bool> {
        jobs::worker_epoch(&self.connection, &self.root, lease)?;
        let bytes: Option<Vec<u8>> = self.connection.query_row(
            "SELECT substr(a.intent,1,4097) FROM service_background_audit a JOIN projects p ON p.binding=a.project WHERE a.project=?1 AND a.intent IS NOT NULL AND a.next_ms<9223372036854775807 AND a.blocked IS NULL AND p.registered=1 AND p.paused=0",
            [lease.identity().0.to_string()], |row| row.get(0),
        ).optional()?;
        let Some(bytes) = bytes else {
            return Ok(false);
        };
        ensure!(bytes.len() <= MAX_STATE, "audit intent exceeds bound");
        let intent: Intent = serde_json::from_slice(&bytes)?;
        ensure!(
            intent.version == 1 && (1..=(512 << 20)).contains(&intent.allowance),
            "invalid automatic audit intent"
        );
        Ok(true)
    }

    /// The native owner supplies an actually opened retained index. Registration
    /// alone cannot admit Verify or create a failing initial-index audit.
    pub fn observe_retained_audit_index(
        &mut self,
        lease: &ProjectLease,
        read: &CurrentRead,
        now_ms: u64,
        allowance: u64,
    ) -> Result<()> {
        self.observe_retained_audit_index_inner(lease, read, now_ms, Some(allowance))
    }

    /// Startup has no accepted work grant. It may observe changed inputs, but
    /// cannot guess a larger allowance and repeatedly unblock fixed work.
    pub fn observe_retained_audit_index_before_grant(
        &mut self,
        lease: &ProjectLease,
        read: &CurrentRead,
        now_ms: u64,
    ) -> Result<()> {
        self.observe_retained_audit_index_inner(lease, read, now_ms, None)
    }

    fn observe_retained_audit_index_inner(
        &mut self,
        lease: &ProjectLease,
        read: &CurrentRead,
        now_ms: u64,
        allowance: Option<u64>,
    ) -> Result<()> {
        let head = read.token()?;
        let registration = self.get(lease.identity().0)?.registration;
        let source = registration.root;
        ensure!(
            registration.collection == read.head().scope.collection,
            "automatic audit index belongs to another collection"
        );
        jobs::worker_epoch(&self.connection, &self.root, lease)?;
        ensure!(
            source == read.head().scope.root,
            "automatic audit index belongs to another source"
        );
        let project = lease.identity().0.to_string();
        let saved: Option<SavedAuditInputs> = self
            .connection
            .query_row(
                "SELECT blocked,intent,next_ms FROM service_background_audit WHERE project=?1",
                [&project],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let (blocked, saved_intent, saved_next_ms) =
            saved.as_ref().cloned().unwrap_or((None, None, 0));
        let previous_intent = saved_intent.as_deref().map(decode_intent).transpose()?;
        let witness = blocked
            .map(|bytes| -> Result<AuditInputWitness> {
                ensure!(bytes.len() <= MAX_STATE, "audit witness exceeds bound");
                let witness: AuditInputWitness = serde_json::from_slice(&bytes)?;
                witness.validate()?;
                Ok(witness)
            })
            .transpose()?;
        let allowance = allowance.unwrap_or_else(|| {
            witness
                .as_ref()
                .map_or(512 << 20, AuditInputWitness::allowance)
        });
        ensure!(
            (1..=(512 << 20)).contains(&allowance),
            "invalid automatic audit allowance"
        );
        let changed = witness
            .map(|witness| -> Result<bool> {
                read.audit_inputs_changed(
                    &witness,
                    crate::service::collection::integrity::verify::declared_audit_policy(),
                    allowance,
                )
            })
            .transpose()?
            .unwrap_or(false);
        let preview_suspend = active_suspension(saved_intent.as_deref(), saved_next_ms, now_ms)?;
        let preview_yield = previous_intent.as_ref().and_then(|intent| intent.yield_job);
        let preview_intent = encode_intent(&Intent {
            version: 1,
            head,
            allowance,
            suspend_until_ms: preview_suspend,
            yield_job: preview_yield,
        })?;
        if !changed && saved_intent.as_ref() == Some(&preview_intent) {
            return Ok(());
        }
        let now_sql = i64::try_from(now_ms)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        jobs::worker_epoch(&tx, &self.root, lease)?;
        // Re-read inside IMMEDIATE so a concurrent review suspension or yield
        // is never dropped when updating head or allowance.
        struct ObservedAuditRow {
            blocked: Option<Vec<u8>>,
            intent: Option<Vec<u8>>,
            next_ms: i64,
            job: Option<String>,
            manual: bool,
        }
        let current = tx
            .query_row(
                "SELECT blocked,intent,next_ms,job,manual FROM service_background_audit WHERE project=?1",
                [&project],
                |row| {
                    Ok(ObservedAuditRow {
                        blocked: row.get(0)?,
                        intent: row.get(1)?,
                        next_ms: row.get(2)?,
                        job: row.get(3)?,
                        manual: row.get(4)?,
                    })
                },
            )
            .optional()?;
        if let Some(ObservedAuditRow {
            blocked: cur_blocked,
            intent: cur_intent,
            next_ms: cur_next_ms,
            job: cur_job,
            manual: cur_manual,
        }) = current
        {
            if cur_next_ms == i64::MAX {
                tx.commit()?;
                return Ok(());
            }
            if cur_blocked != saved.as_ref().and_then(|s| s.0.clone()) {
                tx.commit()?;
                return Ok(());
            }
            let suspend_until_ms = active_suspension(cur_intent.as_deref(), cur_next_ms, now_ms)?;
            let yield_job =
                active_yield_job(cur_intent.as_deref(), cur_job.as_deref(), cur_manual)?;
            let intent = encode_intent(&Intent {
                version: 1,
                head,
                allowance,
                suspend_until_ms,
                yield_job,
            })?;
            let had_no_intent = cur_intent.is_none();
            let cur_head_changed = cur_intent
                .as_deref()
                .map(decode_intent)
                .transpose()?
                .is_none_or(|prior| prior.head != head);
            if !changed && cur_intent.as_ref() == Some(&intent) {
                tx.commit()?;
                return Ok(());
            }
            let reset_next = changed
                || (cur_head_changed && cur_blocked.is_none() && cur_job.is_none())
                || had_no_intent;
            tx.execute(
                "UPDATE service_background_audit SET intent=?1,revision=revision+1,
                 blocked=CASE WHEN ?2 THEN NULL ELSE blocked END,
                 next_ms=CASE WHEN ?3 THEN ?4 ELSE next_ms END
                 WHERE project=?5 AND next_ms<9223372036854775807",
                params![intent, changed, reset_next, now_sql, project],
            )?;
        } else {
            let intent = encode_intent(&Intent {
                version: 1,
                head,
                allowance,
                suspend_until_ms: None,
                yield_job: None,
            })?;
            tx.execute(
                "INSERT OR IGNORE INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
                 VALUES(?1,0,0,NULL,0,0,?2,NULL,NULL,?3)",
                params![project, intent, now_sql],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    /// Wake only the same-head, already-enabled automatic Verify intent.
    /// The worker's lease never authorizes clearing Stop, blocking, or pause.
    pub fn arm_existing_lexical_audit(
        &mut self,
        lease: &ProjectLease,
        head: CurrentToken,
        now_ms: u64,
    ) -> Result<LexicalAuditArm> {
        let now_ms = i64::try_from(now_ms)?;
        ensure!(now_ms < i64::MAX, "invalid lexical audit wake time");
        let project = lease.identity().0.to_string();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        jobs::worker_epoch(&tx, &self.root, lease)?;
        let saved = tx.query_row(
            "SELECT CASE WHEN typeof(a.intent)='blob' THEN substr(a.intent,1,?2) END,
                 a.next_ms,
                 a.job IS NOT NULL OR a.manual<>0
                    OR EXISTS(SELECT 1 FROM service_jobs j WHERE j.project=a.project AND j.state IN('pending','running'))
                    OR EXISTS(SELECT 1 FROM service_background b WHERE b.project=a.project AND b.source_pending=1),
                 a.blocked IS NULL AND p.registered=1,
                 p.paused
             FROM service_background_audit a JOIN projects p ON p.binding=a.project
             WHERE a.project=?1",
            params![project, i64::try_from(MAX_STATE + 1)?],
            |row| Ok(LexicalArmState {
                intent: row.get(0)?,
                next_ms: row.get(1)?,
                busy: row.get(2)?,
                eligible: row.get(3)?,
                paused: row.get(4)?,
            }),
        ).optional()?;
        let Some(saved) = saved else {
            return Ok(LexicalAuditArm::Stale);
        };
        if !saved.eligible || saved.next_ms == i64::MAX {
            return Ok(LexicalAuditArm::Stale);
        }
        let Some(bytes) = saved.intent else {
            return Ok(LexicalAuditArm::Stale);
        };
        let intent = decode_intent(&bytes)?;
        if intent.head != head {
            return Ok(LexicalAuditArm::Stale);
        }
        if saved.busy
            || saved.paused
            || intent.yield_job.is_some()
            || intent
                .suspend_until_ms
                .is_some_and(|until| u64::try_from(now_ms).is_ok_and(|now| now < until))
        {
            return Ok(LexicalAuditArm::Deferred);
        }
        if saved.next_ms > now_ms {
            ensure!(
                tx.execute(
                    "UPDATE service_background_audit SET next_ms=?1,revision=revision+1
                     WHERE project=?2 AND next_ms=?3",
                    params![now_ms, project, saved.next_ms],
                )? == 1,
                "automatic lexical audit wake changed"
            );
        }
        tx.commit()?;
        Ok(LexicalAuditArm::Armed)
    }

    pub fn due_automatic_audits(
        &self,
        now_ms: u64,
        limit: usize,
    ) -> Result<Vec<(ProjectBinding, u64)>> {
        ensure!((1..=32).contains(&limit), "invalid automatic audit page");
        let mut s = self.connection.prepare(
            "SELECT a.project,a.revision,substr(a.intent,1,4097)
             FROM service_background_audit a
             JOIN projects p ON p.binding=a.project
             WHERE a.intent IS NOT NULL AND a.blocked IS NULL AND a.job IS NULL
               AND a.next_ms<=?1
               AND json_valid(CAST(a.intent AS TEXT))
               AND coalesce(json_extract(CAST(a.intent AS TEXT),'$.suspend_until_ms'),0)<=?1
               AND p.registered=1 AND p.paused=0
               AND NOT EXISTS(SELECT 1 FROM service_jobs j WHERE j.project=a.project AND j.state IN('pending','running'))
               AND NOT EXISTS(SELECT 1 FROM service_background b WHERE b.project=a.project AND b.source_pending=1)
             ORDER BY a.next_ms,a.project",
        )?;
        let mut due = Vec::new();
        let mut rows = s.query(params![i64::try_from(now_ms)?])?;
        while let Some(row) = rows.next()? {
            let project_key: String = row.get(0)?;
            let revision: i64 = row.get(1)?;
            let intent_bytes: Vec<u8> = row.get(2)?;
            if decode_intent(&intent_bytes).is_err() {
                continue;
            }
            let Ok(project) = project_key.parse::<ProjectBinding>() else {
                continue;
            };
            let Ok(revision) = u64::try_from(revision) else {
                continue;
            };
            due.push((project, revision));
            if due.len() >= limit {
                break;
            }
        }
        Ok(due)
    }

    /// Suspend automatic checks for `project` while a folder change is under review.
    pub fn suspend_automatic_audit(
        &mut self,
        project: ProjectBinding,
        now_ms: u64,
        duration_ms: u64,
    ) -> Result<()> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        suspend_in(&tx, project, now_ms, duration_ms)?;
        tx.commit()?;
        Ok(())
    }

    /// Suspend automatic checks for the index named by `index_id` while its change is under review.
    pub fn suspend_automatic_audit_for_index(
        &mut self,
        index_id: IndexId,
        now_ms: u64,
        duration_ms: u64,
    ) -> Result<()> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(binding) = tx
            .query_row(
                "SELECT active_registration FROM index_definitions WHERE id=?1 AND tombstone=0",
                [index_id.to_string()],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
        else {
            return Ok(());
        };
        let project: ProjectBinding = binding.parse()?;
        suspend_in(&tx, project, now_ms, duration_ms)?;
        tx.commit()?;
        Ok(())
    }

    /// Clear a temporary review/apply suspension without altering a user Stop.
    pub fn clear_automatic_audit_suspension(
        &mut self,
        project: ProjectBinding,
        now_ms: u64,
    ) -> Result<()> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        clear_suspension_in(&tx, project, now_ms)?;
        tx.commit()?;
        Ok(())
    }

    /// Before a fenced folder change, refuse immediately if any user-started or
    /// other blocking job is active; otherwise suspend automatic checks and, if
    /// an automatic check is running, ask it to yield without disabling the cohort.
    pub fn preempt_automatic_audit_for_index(
        &mut self,
        index_id: IndexId,
        now_ms: u64,
        suspend_ms: u64,
    ) -> Result<AutomaticAuditPreempt> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(binding) = tx
            .query_row(
                "SELECT active_registration FROM index_definitions WHERE id=?1 AND tombstone=0",
                [index_id.to_string()],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
        else {
            return Ok(AutomaticAuditPreempt::Ready { project: None });
        };
        let project: ProjectBinding = binding.parse()?;
        let (_automatic_waiting, automatic_running, blocking) = load_active_jobs(&tx, project)?;
        if !blocking.is_empty() {
            return Err(busy_from_jobs(index_id, blocking, false).into());
        }
        suspend_in(&tx, project, now_ms, suspend_ms)?;
        let result = if let Some(running) = automatic_running.first() {
            if mark_yield_in(&tx, project, running.id, now_ms, suspend_ms)? {
                AutomaticAuditPreempt::Stopping {
                    project,
                    job: running.id,
                }
            } else {
                // Re-classify in case the job was promoted or already finished.
                let (_, _, blocking_now) = load_active_jobs(&tx, project)?;
                if !blocking_now.is_empty() {
                    return Err(busy_from_jobs(index_id, blocking_now, false).into());
                }
                AutomaticAuditPreempt::Ready {
                    project: Some(project),
                }
            }
        } else {
            AutomaticAuditPreempt::Ready {
                project: Some(project),
            }
        };
        tx.commit()?;
        Ok(result)
    }

    /// Read-only poll used while waiting for a yielding automatic check to stop.
    pub fn observe_yielding_automatic_audit(
        &self,
        index_id: IndexId,
        project: ProjectBinding,
        job: Sha256Digest,
    ) -> Result<YieldAuditObservation> {
        let (_automatic_waiting, automatic_running, blocking) =
            load_active_jobs(&self.connection, project)?;
        if !blocking.is_empty() {
            return Ok(YieldAuditObservation::Blocked(busy_from_jobs(
                index_id, blocking, false,
            )));
        }
        if automatic_running.iter().any(|running| running.id == job) {
            return Ok(YieldAuditObservation::StillRunning);
        }
        Ok(YieldAuditObservation::Settled)
    }

    /// Snapshot of currently blocking (or still-running automatic) jobs for a refusal.
    pub fn source_change_busy_for_index(
        &self,
        index_id: IndexId,
        project: ProjectBinding,
        automatic_check_stop_timed_out: bool,
    ) -> Result<SourceChangeBusy> {
        let (_automatic_waiting, automatic_running, blocking) =
            load_active_jobs(&self.connection, project)?;
        if !blocking.is_empty() {
            return Ok(busy_from_jobs(index_id, blocking, false));
        }
        Ok(busy_from_jobs(
            index_id,
            automatic_running,
            automatic_check_stop_timed_out,
        ))
    }
    pub fn automatic_audit_context(
        &self,
        lease: &ProjectLease,
        job: Sha256Digest,
    ) -> Result<Option<AutomaticAuditContext>> {
        let epoch = jobs::worker_epoch(&self.connection, &self.root, lease)?;
        let record = jobs::record(&self.connection, job)?;
        ensure!(
            record.project == lease.identity().0
                && record.state == JobState::Running
                && record.fencing_generation == epoch,
            "stale automatic audit worker"
        );
        self.connection
            .query_row(
                "SELECT campaign,manual FROM service_background_audit WHERE project=?1 AND job=?2",
                params![record.project.to_string(), job.to_string()],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?
            .map(|(campaign, manual)| {
                Ok(AutomaticAuditContext {
                    job,
                    campaign: u64::try_from(campaign)?,
                    epoch,
                    manual,
                })
            })
            .transpose()
    }

    pub(crate) fn retain_lexical_repair_head(
        &self,
        lease: &ProjectLease,
        context: &AutomaticAuditContext,
        previous: CurrentToken,
        current: CurrentToken,
    ) -> Result<()> {
        ensure!(
            previous.incarnation == current.incarnation
                && previous.sequence.checked_add(1) == Some(current.sequence)
                && !context.manual,
            "invalid automatic lexical repair successor"
        );
        let tx =
            rusqlite::Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let epoch = jobs::worker_epoch(&tx, &self.root, lease)?;
        let job = jobs::record(&tx, context.job)?;
        ensure!(
            job.project == lease.identity().0
                && job.kind == JobKind::Verify
                && job.state == JobState::Running
                && job.fencing_generation == context.epoch
                && epoch == context.epoch,
            "stale automatic lexical repair completion"
        );
        let saved: Option<Vec<u8>> = tx
            .query_row(
                "SELECT intent FROM service_background_audit
                 WHERE project=?1 AND job=?2 AND campaign=?3 AND manual=0
                 AND intent IS NOT NULL",
                params![
                    job.project.to_string(),
                    job.id.to_string(),
                    i64::try_from(context.campaign)?
                ],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(saved) = saved {
            ensure!(saved.len() <= MAX_STATE, "audit intent exceeds bound");
            let mut intent: Intent = serde_json::from_slice(&saved)?;
            ensure!(
                intent.version == 1,
                "unknown automatic audit intent version"
            );
            if intent.head == previous {
                intent.head = current;
                tx.execute(
                    "UPDATE service_background_audit SET intent=?1 WHERE project=?2",
                    params![serde_json::to_vec(&intent)?, job.project.to_string()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn complete_automatic_audit(
        &mut self,
        lease: &ProjectLease,
        proof: &crate::service::collection::integrity::verify::QueryComponentAuditProof,
        now_ms: u64,
    ) -> Result<()> {
        let bytes = serde_json::to_vec(proof.observation())?;
        ensure!(bytes.len() <= MAX_STATE, "audit coverage exceeds bound");
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let epoch = jobs::worker_epoch(&tx, &self.root, lease)?;
        let record = jobs::record(&tx, proof.job())?;
        ensure!(
            record.project == lease.identity().0
                && record.kind == JobKind::Verify
                && record.state == JobState::Running
                && record.fencing_generation == epoch
                && proof.matches(&tx, &record)?,
            "foreign automatic audit completion"
        );
        let revision = proof.revision();
        super::super::super::integrity_guard::require_no_owner_damage(
            &tx,
            record.project,
            revision.incarnation,
        )?;
        ensure!(tx.execute("UPDATE service_background_audit SET job=NULL,parked=0,coverage=?1,blocked=NULL,next_ms=?2,revision=revision+1 WHERE project=?3 AND job=?4 AND manual=0 AND intent IS NOT NULL AND NOT EXISTS(SELECT 1 FROM service_job_cancellation WHERE job=?4)",params![bytes,i64::try_from(next_audit_due(proof.observation()).max(now_ms.saturating_add(TURN_DELAY_MS)))?,record.project.to_string(),record.id.to_string()])?==1,"automatic audit was stopped, promoted or changed");
        tx.execute(
            "DELETE FROM service_recovery_budget WHERE scope=?1 AND engine=?2",
            params![
                format!("integrity:{}", record.project),
                record.id.to_string()
            ],
        )?;
        let outcome = airk_core::service::JobOutcome::Succeeded {
            revision: Some(revision),
        };
        tx.execute(
            "UPDATE service_jobs SET state='succeeded',outcome=?1 WHERE id=?2",
            params![serde_json::to_vec(&outcome)?, record.id.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn park_automatic_audit(
        &mut self,
        lease: &ProjectLease,
        job: Sha256Digest,
        drained: &AuditDrainProof,
        blocked: Option<&AuditInputWitness>,
        now_ms: u64,
    ) -> Result<()> {
        let blocked = blocked
            .map(|w| {
                w.validate()?;
                let bytes = serde_json::to_vec(w)?;
                ensure!(bytes.len() <= MAX_STATE, "audit witness exceeds bound");
                Ok::<_, anyhow::Error>(bytes)
            })
            .transpose()?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let epoch = jobs::worker_epoch(&tx, &self.root, lease)?;
        let record = jobs::record(&tx, job)?;
        ensure!(
            record.project == lease.identity().0
                && record.kind == JobKind::Verify
                && record.state == JobState::Running
                && record.fencing_generation == epoch
                && drained.matches(&tx, &record)?,
            "foreign audit handoff"
        );
        // Drain removes only a fresh live veto; inherited uncertainty survives.
        super::super::super::integrity_guard::completed(
            &tx,
            &record,
            &airk_core::service::JobOutcome::Canceled,
            Some(crate::service::registry::AuditEvidence::Drained(drained)),
        )?;
        ensure!(tx.execute("UPDATE service_background_audit SET parked=1,blocked=?1,next_ms=?2,revision=revision+1 WHERE project=?3 AND job=?4 AND manual=0 AND intent IS NOT NULL AND NOT EXISTS(SELECT 1 FROM service_job_cancellation WHERE job=?4)",params![blocked,i64::try_from(now_ms.saturating_add(TURN_DELAY_MS))?,record.project.to_string(),job.to_string()])?==1,"automatic audit was stopped, promoted or changed");
        ensure!(
            tx.execute(
                "UPDATE service_jobs SET state='pending' WHERE id=?1 AND state='running'",
                [job.to_string()]
            )? == 1,
            "audit handoff changed"
        );
        tx.execute(
            "DELETE FROM service_progress WHERE job=?1",
            [job.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{identity::Incarnation, service::ProjectRegistration};
    fn fixture() -> Result<(
        tempfile::TempDir,
        ServiceRegistry,
        ProjectLease,
        crate::service::data_scope::BoundDataRoot,
    )> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let control = base.join("control");
        let data = base.join("data");
        let source = base.join("source");
        for path in [&control, &data, &source] {
            std::fs::create_dir(path)?;
        }
        let namespace = Incarnation::from_bytes([71; 16]);
        let mut registry = ServiceRegistry::open(&control, namespace)?;
        let project = ProjectRegistration::new(
            source.to_string_lossy().into_owned(),
            data.to_string_lossy().into_owned(),
            "audit".into(),
        )?;
        registry.register(&project)?;
        let mut lease = ProjectLease::acquire(&control, project.binding)?;
        registry.admit_worker(&mut lease)?;
        let bound = crate::service::data_scope::bind(&data, &control, registry.incarnation()?)?;
        registry.connection.execute(
            "INSERT INTO service_background_audit VALUES(?1,0,0,NULL,0,0,?2,NULL,NULL,0)",
            params![
                project.binding.to_string(),
                serde_json::to_vec(&Intent {
                    version: 1,
                    head: CurrentToken {
                        incarnation: Incarnation::from_bytes([91; 16]),
                        sequence: 0,
                        digest: Sha256Digest::from_bytes([92; 32])
                    },
                    allowance: 512 << 20,
                    suspend_until_ms: None,
                    yield_job: None,
                })?
            ],
        )?;
        Ok((temp, registry, lease, bound))
    }
    fn enqueue(
        registry: &mut ServiceRegistry,
        lease: &ProjectLease,
    ) -> Result<airk_core::service::JobRecord> {
        let revision: i64 = registry.connection.query_row(
            "SELECT revision FROM service_background_audit WHERE project=?1",
            [lease.identity().0.to_string()],
            |row| row.get(0),
        )?;
        registry.enqueue_automatic_audit(
            lease.identity().0,
            u64::try_from(revision)?,
            Incarnation::from_bytes([72; 16]),
            Incarnation::from_bytes([73; 16]),
            0,
        )
    }

    fn retained_index(
        registry: &ServiceRegistry,
        lease: &ProjectLease,
    ) -> Result<(
        crate::service::collection::Collection,
        std::sync::Arc<CurrentRead>,
    )> {
        use crate::current::{CurrentScope, plain_tests};
        let registration = registry.get(lease.identity().0)?.registration;
        let incarnation = Incarnation::from_bytes([91; 16]);
        let collection = crate::service::collection::Collection::initialize(
            std::path::Path::new(&registration.data_root),
            &registration.root,
            &registration.collection,
            incarnation,
        )?;
        let store = collection.selected_store()?;
        let scope = CurrentScope {
            root: registration.root,
            collection: registration.collection,
            incarnation,
        };
        plain_tests::initialize(&store, &scope)?;
        Ok((collection, store.current_read(&scope)?))
    }

    #[test]
    fn search_wake_arms_only_same_head_and_respects_stop_pause_and_inflight() -> Result<()> {
        let (_temp, mut registry, lease, _bound) = fixture()?;
        let head = CurrentToken {
            incarnation: Incarnation::from_bytes([91; 16]),
            sequence: 0,
            digest: Sha256Digest::from_bytes([92; 32]),
        };
        registry
            .connection
            .execute("UPDATE service_background_audit SET next_ms=500", [])?;
        let other = CurrentToken {
            sequence: 1,
            ..head
        };
        assert_eq!(
            registry.arm_existing_lexical_audit(&lease, other, 0)?,
            LexicalAuditArm::Stale
        );
        assert!(registry.due_automatic_audits(0, 8)?.is_empty());

        registry.pause(lease.identity().0, true)?;
        assert_eq!(
            registry.arm_existing_lexical_audit(&lease, head, 0)?,
            LexicalAuditArm::Deferred
        );
        assert!(registry.due_automatic_audits(0, 8)?.is_empty());
        registry.pause(lease.identity().0, false)?;
        assert_eq!(
            registry.arm_existing_lexical_audit(&lease, head, 0)?,
            LexicalAuditArm::Armed
        );
        let due = registry.due_automatic_audits(0, 8)?;
        assert_eq!(due.len(), 1);
        assert_eq!(
            registry.arm_existing_lexical_audit(&lease, head, 0)?,
            LexicalAuditArm::Armed
        );
        assert_eq!(registry.due_automatic_audits(0, 8)?, due);

        let job = enqueue(&mut registry, &lease)?;
        assert_eq!(
            registry.arm_existing_lexical_audit(&lease, head, 0)?,
            LexicalAuditArm::Deferred
        );
        registry.cancel_pending(job.id)?;
        assert_eq!(
            registry.arm_existing_lexical_audit(&lease, head, 0)?,
            LexicalAuditArm::Stale
        );
        assert!(registry.due_automatic_audits(500, 8)?.is_empty());
        Ok(())
    }

    #[test]
    fn stopped_audit_stays_stopped_until_explicit_resume_then_observed_index_is_due() -> Result<()>
    {
        let (_temp, mut registry, lease, _bound) = fixture()?;
        registry
            .connection
            .execute("DELETE FROM service_background_audit", [])?;
        assert!(registry.due_automatic_audits(0, 8)?.is_empty());
        let (_collection, read) = retained_index(&registry, &lease)?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job = enqueue(&mut registry, &lease)?;
        registry.cancel_pending(job.id)?;
        for allowance in [512 << 20, 256 << 20] {
            registry.observe_retained_audit_index(&lease, &read, 100, allowance)?;
            assert!(registry.due_automatic_audits(100, 8)?.is_empty());
        }
        let row: (Option<String>, Option<Vec<u8>>) = registry.connection.query_row(
            "SELECT job,intent FROM service_background_audit",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(row, (None, None));
        registry.pause(lease.identity().0, true)?;
        registry.pause(lease.identity().0, false)?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        assert_eq!(registry.due_automatic_audits(0, 8)?.len(), 1);
        let next = registry.enqueue_automatic_audit(
            lease.identity().0,
            registry.due_automatic_audits(0, 8)?[0].1,
            Incarnation::from_bytes([93; 16]),
            Incarnation::from_bytes([94; 16]),
            0,
        )?;
        assert_ne!(job.id, next.id);
        Ok(())
    }

    #[test]
    fn unchanged_blocked_component_never_reclaims_but_changed_allowance_resumes_same_job()
    -> Result<()> {
        let (_temp, mut registry, lease, bound) = fixture()?;
        let (_collection, read) = retained_index(&registry, &lease)?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job = enqueue(&mut registry, &lease)?;
        registry.claim_job_id(&lease, job.id)?.expect("first turn");
        let witness = read.file_audit_witness(
            "missing.txt",
            crate::service::collection::integrity::verify::declared_audit_policy(),
            512 << 20,
        )?;
        let drained = registry.drained_verify_before_execution(&lease, &bound, job.id)?;
        registry.park_automatic_audit(&lease, job.id, &drained, Some(&witness), 0)?;
        registry.observe_retained_audit_index(&lease, &read, 100, 512 << 20)?;
        assert!(registry.next_pending_job(lease.identity().0)?.is_none());
        registry.observe_retained_audit_index(&lease, &read, 0, 256 << 20)?;
        assert_eq!(
            registry
                .next_pending_job(lease.identity().0)?
                .expect("changed input")
                .id,
            job.id
        );
        let claim = registry
            .claim_job_id(&lease, job.id)?
            .expect("same job resume");
        assert_eq!(claim.attempts, 1);
        Ok(())
    }

    #[test]
    fn lower_memory_turn_keeps_its_actual_blocked_allowance_without_reactivating() -> Result<()> {
        let (_temp, mut registry, lease, bound) = fixture()?;
        let (_collection, read) = retained_index(&registry, &lease)?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job = enqueue(&mut registry, &lease)?;
        registry
            .claim_job_id(&lease, job.id)?
            .expect("lower memory turn");
        let witness = read.file_audit_witness(
            "missing.txt",
            crate::service::collection::integrity::verify::declared_audit_policy(),
            64 << 20,
        )?;
        let drained = registry.drained_verify_before_execution(&lease, &bound, job.id)?;
        registry.park_automatic_audit(&lease, job.id, &drained, Some(&witness), 0)?;
        for now in [100, 200, 300] {
            registry.observe_retained_audit_index(&lease, &read, now, 64 << 20)?;
            registry.observe_retained_audit_index_before_grant(&lease, &read, now)?;
            assert!(registry.next_pending_job(lease.identity().0)?.is_none());
            assert!(registry.claim_job_id(&lease, job.id)?.is_none());
        }
        let source = registry.enqueue_internal(
            lease.identity().0,
            Incarnation::from_bytes([97; 16]),
            JobKind::Index,
            Incarnation::from_bytes([98; 16]),
        )?;
        registry
            .claim_job_id(&lease, source.id)?
            .expect("unrelated source work");
        registry.complete_job(
            &lease,
            source.id,
            airk_core::service::JobOutcome::Succeeded { revision: None },
        )?;
        registry.observe_retained_audit_index_before_grant(&lease, &read, 400)?;
        assert!(registry.next_pending_job(lease.identity().0)?.is_none());
        Ok(())
    }

    #[test]
    fn physical_completion_schedules_from_original_component_dates_and_manual_completion_preserves_them()
    -> Result<()> {
        let (_temp, mut registry, lease, bound) = fixture()?;
        let (collection, read) = retained_index(&registry, &lease)?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job = enqueue(&mut registry, &lease)?;
        registry
            .claim_job_id(&lease, job.id)?
            .expect("physical turn");
        let context = registry
            .automatic_audit_context(&lease, job.id)?
            .expect("cohort");
        let turn = {
            let owner = collection.integrity_owner(&registry, &lease, &bound)?;
            owner.anchor(&read)?;
            let store = collection.selected_store()?;
            let mut writer = store.lock()?;
            owner.verify_automatic_turn(&mut writer, &context, 32, 512 << 20, 10, || Ok(()))?
        };
        let query = turn
            .query_completed
            .as_ref()
            .expect("actual declared proof");
        registry.complete_automatic_audit(&lease, query, 100)?;
        assert!(
            registry
                .due_automatic_audits(AUDIT_PERIOD_MS + 9, 8)?
                .is_empty()
        );
        assert_eq!(
            registry
                .due_automatic_audits(AUDIT_PERIOD_MS + 10, 8)?
                .len(),
            1
        );
        let observed = registry
            .retained_audit_observation(lease.identity().0)?
            .expect("physical dates");
        assert_eq!(observed.lexical_unix_ms, 10);
        assert_eq!(observed.source_first_unix_ms, 10);

        // A promoted whole-Verify success must use those retained physical dates,
        // rather than postpone its next physical audit by a day from settlement.
        registry.connection.execute(
            "UPDATE service_background_audit SET job=?1,manual=1",
            [job.id.to_string()],
        )?;
        finished(&registry.connection, job.id, true, 100)?;
        settle_terminal(&registry.connection, lease.identity().0)?;
        let (enabled, next): (bool, i64) = registry.connection.query_row(
            "SELECT intent IS NOT NULL,next_ms FROM service_background_audit",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert!(enabled);
        assert_eq!(u64::try_from(next)?, AUDIT_PERIOD_MS + 10);
        assert_eq!(
            serde_json::to_value(
                registry
                    .retained_audit_observation(lease.identity().0)?
                    .expect("dates retained")
            )?,
            serde_json::to_value(observed)?,
        );
        Ok(())
    }

    #[test]
    fn stale_automatic_context_after_real_worker_recovery_cannot_touch_audit_receipts() -> Result<()>
    {
        let (_temp, mut registry, lease, bound) = fixture()?;
        let (collection, read) = retained_index(&registry, &lease)?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job = enqueue(&mut registry, &lease)?;
        registry
            .claim_job_id(&lease, job.id)?
            .expect("original claim");
        let stale = registry
            .automatic_audit_context(&lease, job.id)?
            .expect("original context");
        let project = lease.identity().0;
        drop(lease);
        let mut lease = ProjectLease::acquire(&registry.root, project)?;
        registry.admit_worker(&mut lease)?;
        registry.recover_jobs(&lease)?;
        registry
            .claim_job_id(&lease, job.id)?
            .expect("recovered claim");
        let fresh = registry
            .automatic_audit_context(&lease, job.id)?
            .expect("recovered context");
        let registration = registry.get(project)?.registration;
        let directory = std::path::Path::new(&registration.data_root)
            .join("collections-1.4")
            .join(&registration.collection);
        let receipts = || -> Result<Vec<Option<Vec<u8>>>> {
            [
                "integrity-observation.json",
                "integrity-projection.json",
                "integrity-recovery.json",
            ]
            .into_iter()
            .map(|name| match std::fs::read(directory.join(name)) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.into()),
            })
            .collect()
        };
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        owner.anchor(&read)?;
        let store = collection.selected_store()?;
        let mut writer = store.lock()?;
        let before = receipts()?;
        let changes = registry.connection.total_changes();
        assert!(
            owner
                .verify_automatic_turn(&mut writer, &stale, 32, 512 << 20, 100, || Ok(()))
                .is_err()
        );
        assert_eq!(receipts()?, before);
        assert_eq!(registry.connection.total_changes(), changes);
        let turn =
            owner.verify_automatic_turn(&mut writer, &fresh, 32, 512 << 20, 100, || Ok(()))?;
        assert!(turn.query_completed.is_some());
        Ok(())
    }

    #[test]
    fn malformed_enabled_audit_intent_refuses_private_queries_and_fixed_blocking_uses_strict_fallback()
    -> Result<()> {
        let (_temp, mut registry, lease, bound) = fixture()?;
        registry.connection.execute(
            "UPDATE service_background_audit SET intent=?1",
            [b"{}".as_slice()],
        )?;
        assert!(registry.private_query_maintenance_enabled(&lease).is_err());
        let (_collection, read) = retained_index(&registry, &lease)?;
        assert!(
            registry
                .observe_retained_audit_index_before_grant(&lease, &read, 0)
                .is_err()
        );
        let preserved: Vec<u8> = registry.connection.query_row(
            "SELECT intent FROM service_background_audit",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(preserved, b"{}");
        registry
            .connection
            .execute("UPDATE service_background_audit SET intent=NULL", [])?;
        registry.observe_retained_audit_index_before_grant(&lease, &read, 0)?;
        assert!(registry.private_query_maintenance_enabled(&lease)?);
        let job = enqueue(&mut registry, &lease)?;
        registry
            .claim_job_id(&lease, job.id)?
            .expect("blocking turn");
        let witness = read.file_audit_witness(
            "missing.txt",
            crate::service::collection::integrity::verify::declared_audit_policy(),
            512 << 20,
        )?;
        let drained = registry.drained_verify_before_execution(&lease, &bound, job.id)?;
        registry.park_automatic_audit(&lease, job.id, &drained, Some(&witness), 0)?;
        assert!(!registry.private_query_maintenance_enabled(&lease)?);
        Ok(())
    }

    #[test]
    fn automatic_turn_yields_to_foreground_in_an_independent_project() -> Result<()> {
        let (_temp, mut registry, lease, _bound) = fixture()?;
        let job = enqueue(&mut registry, &lease)?;
        let other =
            ProjectRegistration::new("/other-source".into(), "/other-data".into(), "other".into())?;
        registry.register(&other)?;
        let foreground = registry.enqueue_internal(
            other.binding,
            Incarnation::from_bytes([95; 16]),
            JobKind::Index,
            Incarnation::from_bytes([96; 16]),
        )?;
        assert!(registry.next_pending_job(lease.identity().0)?.is_none());
        assert!(registry.claim_job_id(&lease, job.id)?.is_none());
        registry.cancel_pending(foreground.id)?;
        assert!(registry.claim_job_id(&lease, job.id)?.is_some());
        Ok(())
    }

    #[test]
    fn unrelated_source_recovery_does_not_starve_a_runnable_audit() -> Result<()> {
        let (_temp, mut registry, lease, _bound) = fixture()?;
        let job = enqueue(&mut registry, &lease)?;
        let other = ProjectRegistration::new(
            "/waiting-source".into(),
            "/waiting-data".into(),
            "waiting".into(),
        )?;
        registry.register(&other)?;
        let mut other_lease = ProjectLease::acquire(&registry.root, other.binding)?;
        registry.admit_worker(&mut other_lease)?;
        let waiting = registry.enqueue_internal(
            other.binding,
            Incarnation::from_bytes([99; 16]),
            JobKind::Index,
            Incarnation::from_bytes([100; 16]),
        )?;
        registry
            .claim_job_id(&other_lease, waiting.id)?
            .expect("index job");
        assert!(registry.defer_job_failure(
            &other_lease,
            waiting.id,
            "source_unavailable",
            &crate::service::registry::RecoveryCondition::Source,
            0
        )?);
        assert!(registry.next_pending_job(other.binding)?.is_none());
        assert_eq!(
            registry
                .next_pending_job(lease.identity().0)?
                .expect("audit remains runnable")
                .id,
            job.id
        );
        assert!(registry.claim_job_id(&lease, job.id)?.is_some());
        Ok(())
    }
    #[test]
    fn automatic_clean_turns_resume_same_job_beyond_crash_limit_and_real_interruption_changes_campaign()
    -> Result<()> {
        let (_temp, mut registry, lease, bound) = fixture()?;
        let job = enqueue(&mut registry, &lease)?;
        let mut key = None;
        for _ in 0..6 {
            // Explicit clock advancement in this fixture avoids a wall-clock sleep.
            registry
                .connection
                .execute("UPDATE service_background_audit SET next_ms=0", [])?;
            let claimed = registry
                .claim_job_id(&lease, job.id)?
                .expect("automatic turn eligible");
            assert_eq!(claimed.attempts, 1);
            let context = registry
                .automatic_audit_context(&lease, job.id)?
                .expect("automatic context");
            assert!(key.is_none_or(|key| key == context.progress_key()));
            key = Some(context.progress_key());
            let drain = registry.drained_verify_before_execution(&lease, &bound, job.id)?;
            registry.park_automatic_audit(&lease, job.id, &drain, None, 0)?;
            assert_eq!(registry.job(job.id)?.state, JobState::Pending);
            assert_eq!(
                registry.integrity_audit_state(&lease)?,
                crate::service::registry::IntegrityAuditState::Clear
            );
        }
        registry
            .connection
            .execute("UPDATE service_background_audit SET next_ms=0", [])?;
        registry.claim_job_id(&lease, job.id)?.expect("last claim");
        let project = lease.identity().0;
        drop(lease);
        let mut next = ProjectLease::acquire(&registry.root, project)?;
        registry.admit_worker(&mut next)?;
        registry.recover_jobs(&next)?;
        let claimed = registry
            .claim_job_id(&next, job.id)?
            .expect("interrupted turn retry");
        assert_eq!(claimed.attempts, 2);
        let context = registry
            .automatic_audit_context(&next, job.id)?
            .expect("retry context");
        assert_ne!(Some(context.progress_key()), key);
        assert!(matches!(
            registry.integrity_audit_state(&next)?,
            crate::service::registry::IntegrityAuditState::Unresolved { .. }
        ));
        Ok(())
    }
    #[test]
    fn pending_automatic_audit_yields_to_foreground_and_manual_verify_promotion_preserves_whole_request()
    -> Result<()> {
        let (_temp, mut registry, lease, _bound) = fixture()?;
        let auto = enqueue(&mut registry, &lease)?;
        let source = registry.enqueue_internal(
            lease.identity().0,
            Incarnation::from_bytes([75; 16]),
            JobKind::Index,
            Incarnation::from_bytes([76; 16]),
        )?;
        assert_eq!(
            registry
                .next_pending_job(lease.identity().0)?
                .expect("source first")
                .id,
            source.id
        );
        assert!(registry.claim_job_id(&lease, auto.id)?.is_none());
        registry.cancel_pending(source.id)?;
        let (namespace, epoch) = registry.request_epoch()?;
        let manual = registry.enqueue(
            lease.identity().0,
            namespace,
            &airk_core::service::RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([77; 16]),
            },
            JobKind::Verify,
        )?;
        assert_eq!(manual.id, auto.id);
        registry
            .claim_job_id(&lease, auto.id)?
            .expect("promoted claim");
        assert!(
            registry
                .automatic_audit_context(&lease, auto.id)?
                .expect("promoted context")
                .manual()
        );
        Ok(())
    }
    #[test]
    fn automatic_intent_is_durable_when_queue_pressure_refuses_admission_and_pause_defers_it()
    -> Result<()> {
        let (_temp, mut registry, lease, _bound) = fixture()?;
        let project = lease.identity().0;
        registry.pause(project, true)?;
        assert!(registry.due_automatic_audits(0, 8)?.is_empty());
        registry.pause(project, false)?;
        assert_eq!(registry.due_automatic_audits(0, 8)?.len(), 1);
        registry.connection.execute_batch("CREATE TEMP TRIGGER refuse_audit_job BEFORE INSERT ON service_jobs BEGIN SELECT RAISE(ABORT,'queue pressure'); END;")?;
        assert!(enqueue(&mut registry, &lease).is_err());
        assert_eq!(registry.due_automatic_audits(0, 8)?.len(), 1);
        registry
            .connection
            .execute_batch("DROP TRIGGER refuse_audit_job;")?;
        let job = enqueue(&mut registry, &lease)?;
        registry.cancel_pending(job.id)?;
        assert!(
            registry
                .due_automatic_audits(i64::MAX as u64, 8)?
                .is_empty()
        );
        Ok(())
    }
    #[test]
    fn actual_manual_verify_proof_schedules_unassociated_cohort_and_resumes_after_stop()
    -> Result<()> {
        for stopped in [false, true] {
            let (_temp, mut registry, lease, bound) = fixture()?;
            let (collection, read) = retained_index(&registry, &lease)?;
            registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
            if stopped {
                let automatic = enqueue(&mut registry, &lease)?;
                registry.cancel_pending(automatic.id)?;
                assert!(!registry.private_query_maintenance_enabled(&lease)?);
            }
            let (namespace, epoch) = registry.request_epoch()?;
            let manual = registry.enqueue(
                lease.identity().0,
                Incarnation::from_bytes([101; 16]),
                &airk_core::service::RequestKey {
                    namespace,
                    epoch,
                    nonce: Incarnation::from_bytes([102; 16]),
                },
                JobKind::Verify,
            )?;
            registry
                .claim_job_id(&lease, manual.id)?
                .expect("manual claim");
            let turn = {
                let owner = collection.integrity_owner(&registry, &lease, &bound)?;
                owner.anchor(&read)?;
                let store = collection.selected_store()?;
                let mut writer = store.lock()?;
                owner.verify_turn(&mut writer, manual.id, 32, 512 << 20, 100, || Ok(()))?
            };
            let whole = turn.completed.as_ref().expect("whole physical proof");
            let mut foreign_revision = whole.revision()?;
            foreign_revision.generation += 1;
            let control = registry.root.join("service-1.4.sqlite3");
            let before = std::fs::read(&control)?;
            let changes = registry.connection.total_changes();
            assert!(
                registry
                    .complete_job_with_query_audit_at(
                        &lease,
                        manual.id,
                        airk_core::service::JobOutcome::Succeeded {
                            revision: Some(foreign_revision)
                        },
                        200,
                        None,
                        (
                            Some(crate::service::registry::AuditEvidence::Complete(whole)),
                            turn.query_completed.as_ref()
                        )
                    )
                    .is_err()
            );
            assert_eq!(std::fs::read(&control)?, before);
            assert_eq!(registry.connection.total_changes(), changes);
            registry.complete_job_with_query_audit_at(
                &lease,
                manual.id,
                airk_core::service::JobOutcome::Succeeded {
                    revision: Some(whole.revision()?),
                },
                200,
                None,
                (
                    Some(crate::service::registry::AuditEvidence::Complete(whole)),
                    turn.query_completed.as_ref(),
                ),
            )?;
            registry.observe_retained_audit_index(&lease, &read, 300, 64 << 20)?;
            assert_eq!(registry.job(manual.id)?.state, JobState::Succeeded);
            assert!(registry.private_query_maintenance_enabled(&lease)?);
            assert!(registry.due_automatic_audits(200, 8)?.is_empty());
            assert_eq!(
                registry
                    .due_automatic_audits(AUDIT_PERIOD_MS + 100, 8)?
                    .len(),
                1
            );
            assert_eq!(
                registry
                    .retained_audit_observation(lease.identity().0)?
                    .expect("actual dated observation")
                    .source_first_unix_ms,
                100
            );
        }
        Ok(())
    }
    #[test]
    fn actual_proof_then_cancel_never_reenables_any_manual_cohort_shape() -> Result<()> {
        for shape in 0..5 {
            let (_temp, mut registry, lease, bound) = fixture()?;
            let (collection, read) = retained_index(&registry, &lease)?;
            let project = lease.identity().0;
            if shape == 0 {
                registry
                    .connection
                    .execute("DELETE FROM service_background_audit", [])?;
            } else {
                registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
            }
            let accept_manual =
                |registry: &mut ServiceRegistry, nonce| -> Result<airk_core::service::JobRecord> {
                    let (namespace, epoch) = registry.request_epoch()?;
                    registry.enqueue(
                        project,
                        Incarnation::from_bytes([103; 16]),
                        &airk_core::service::RequestKey {
                            namespace,
                            epoch,
                            nonce: Incarnation::from_bytes([nonce; 16]),
                        },
                        JobKind::Verify,
                    )
                };
            let mut accepted_manual = None;
            let older = if shape >= 2 {
                let automatic = enqueue(&mut registry, &lease)?;
                if shape >= 3 {
                    registry
                        .claim_job_id(&lease, automatic.id)?
                        .expect("older automatic turn");
                    accepted_manual = Some(accept_manual(&mut registry, 104)?);
                    let drain =
                        registry.drained_verify_before_execution(&lease, &bound, automatic.id)?;
                    registry.park_automatic_audit(&lease, automatic.id, &drain, None, 0)?;
                }
                Some(automatic.id)
            } else {
                None
            };
            let manual = match accepted_manual {
                Some(job) => job,
                None => accept_manual(&mut registry, 104)?,
            };
            registry
                .claim_job_id(&lease, manual.id)?
                .expect("manual turn");
            if shape == 4 {
                assert_eq!(
                    accept_manual(&mut registry, 105)?.id,
                    older.expect("older promoted request")
                );
            }
            let turn = {
                let owner = collection.integrity_owner(&registry, &lease, &bound)?;
                owner.anchor(&read)?;
                let store = collection.selected_store()?;
                let mut writer = store.lock()?;
                owner.verify_turn(&mut writer, manual.id, 32, 512 << 20, 100, || Ok(()))?
            };
            let whole = turn
                .completed
                .as_ref()
                .expect("actual physical proof before Stop");
            registry.request_cancellation(manual.id)?;
            let settled = registry.complete_job_with_query_audit_at(
                &lease,
                manual.id,
                airk_core::service::JobOutcome::Succeeded {
                    revision: Some(whole.revision()?),
                },
                200,
                None,
                (
                    Some(crate::service::registry::AuditEvidence::Complete(whole)),
                    turn.query_completed.as_ref(),
                ),
            )?;
            assert_eq!(settled.state, JobState::Canceled);
            assert!(matches!(
                settled.outcome,
                Some(airk_core::service::JobOutcome::Canceled)
            ));
            assert!(!registry.private_query_maintenance_enabled(&lease)?);
            assert!(registry.retained_audit_observation(project)?.is_none());
            registry.observe_retained_audit_index_before_grant(&lease, &read, 300)?;
            assert!(
                registry
                    .due_automatic_audits(i64::MAX as u64, 8)?
                    .is_empty()
            );
            if shape == 4 {
                let other = older.expect("promoted request retained");
                assert_eq!(registry.job(other)?.state, JobState::Pending);
                assert_eq!(
                    registry
                        .next_pending_job(project)?
                        .expect("other manual still runnable")
                        .id,
                    other
                );
            } else {
                if shape == 3 {
                    assert_eq!(
                        registry.job(older.expect("older automatic"))?.state,
                        JobState::Canceled
                    );
                }
                registry.pause(project, true)?;
                registry.pause(project, false)?;
                registry.observe_retained_audit_index_before_grant(&lease, &read, 400)?;
                assert_eq!(registry.due_automatic_audits(400, 8)?.len(), 1);
                registry.request_cancellation(manual.id)?;
                assert!(registry.private_query_maintenance_enabled(&lease)?);
            }
        }
        Ok(())
    }

    #[test]
    fn schema_15_intent_without_optional_fields_round_trips_byte_identically() -> Result<()> {
        let head = CurrentToken {
            incarnation: Incarnation::from_bytes([41; 16]),
            sequence: 7,
            digest: Sha256Digest::from_bytes([42; 32]),
        };
        let legacy_json = format!(
            r#"{{"version":1,"head":{{"incarnation":"{}","sequence":7,"digest":"{}"}},"allowance":{}}}"#,
            head.incarnation,
            head.digest,
            512u64 << 20
        );
        let legacy_bytes = legacy_json.into_bytes();
        let decoded = decode_intent(&legacy_bytes)?;
        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.head, head);
        assert_eq!(decoded.allowance, 512u64 << 20);
        assert_eq!(decoded.suspend_until_ms, None);
        assert_eq!(decoded.yield_job, None);
        let reencoded = encode_intent(&decoded)?;
        assert_eq!(
            reencoded, legacy_bytes,
            "schema 15 intent without new fields must round-trip to identical bytes"
        );
        Ok(())
    }

    #[test]
    fn suspension_blocks_audit_start_with_intent_null_intent_or_missing_row_and_expires_after_review()
    -> Result<()> {
        let (_temp, mut registry, lease, _bound) = fixture()?;
        let project = lease.identity().0;
        let (_collection, read) = retained_index(&registry, &lease)?;

        // (a) Folder with no audit row yet (e.g. after a failed first pass).
        registry
            .connection
            .execute("DELETE FROM service_background_audit", [])?;
        registry.suspend_automatic_audit(project, 1_000, REVIEW_AUDIT_SUSPEND_MS)?;
        registry.observe_retained_audit_index(&lease, &read, 2_000, 512 << 20)?;
        assert!(registry.due_automatic_audits(2_000, 8)?.is_empty());
        assert!(registry.due_automatic_audits(120_999, 8)?.is_empty());
        assert_eq!(registry.due_automatic_audits(121_000, 8)?.len(), 1);

        // (b) Folder whose intent is NULL and next_ms < MAX (not user-stopped).
        registry.connection.execute(
            "UPDATE service_background_audit SET intent=NULL, next_ms=0 WHERE project=?1",
            [project.to_string()],
        )?;
        registry.suspend_automatic_audit(project, 5_000, REVIEW_AUDIT_SUSPEND_MS)?;
        registry.observe_retained_audit_index(&lease, &read, 6_000, 512 << 20)?;
        assert!(registry.due_automatic_audits(6_000, 8)?.is_empty());
        assert!(registry.due_automatic_audits(124_999, 8)?.is_empty());
        assert_eq!(registry.due_automatic_audits(125_000, 8)?.len(), 1);

        // (c) Folder with an existing intent; abandoned review expires after REVIEW_AUDIT_SUSPEND_MS.
        registry.suspend_automatic_audit(project, 10_000, REVIEW_AUDIT_SUSPEND_MS)?;
        assert!(registry.due_automatic_audits(129_999, 8)?.is_empty());
        let rev: i64 = registry.connection.query_row(
            "SELECT revision FROM service_background_audit WHERE project=?1",
            [project.to_string()],
            |row| row.get(0),
        )?;
        assert!(
            registry
                .enqueue_automatic_audit(
                    project,
                    u64::try_from(rev)?,
                    Incarnation::from_bytes([74; 16]),
                    Incarnation::from_bytes([75; 16]),
                    129_999,
                )
                .is_err(),
            "suspended audit cannot be enqueued before deadline"
        );
        assert_eq!(registry.due_automatic_audits(130_000, 8)?.len(), 1);

        // (d) User-stopped cohort (next_ms == MAX) is never touched by suspend or clear.
        registry.connection.execute(
            "UPDATE service_background_audit SET intent=NULL, next_ms=9223372036854775807 WHERE project=?1",
            [project.to_string()],
        )?;
        registry.suspend_automatic_audit(project, 200_000, REVIEW_AUDIT_SUSPEND_MS)?;
        registry.clear_automatic_audit_suspension(project, 200_000)?;
        let next_ms: i64 = registry.connection.query_row(
            "SELECT next_ms FROM service_background_audit WHERE project=?1",
            [project.to_string()],
            |row| row.get(0),
        )?;
        assert_eq!(next_ms, i64::MAX);
        Ok(())
    }

    #[test]
    fn rearm_new_head_and_intent_rewrites_preserve_active_suspension_and_yield() -> Result<()> {
        let (_temp, mut registry, lease, _bound) = fixture()?;
        let project = lease.identity().0;
        let (_collection, read) = retained_index(&registry, &lease)?;
        let head = read.token()?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job = enqueue(&mut registry, &lease)?;
        registry.claim_job_id(&lease, job.id)?.expect("running");

        // Mark yield + suspension on the running automatic check.
        assert!(mark_yield_in(
            &registry.connection,
            project,
            job.id,
            2_000,
            REVIEW_AUDIT_SUSPEND_MS
        )?);
        let read_intent = |registry: &ServiceRegistry| -> Result<Intent> {
            let bytes: Vec<u8> = registry.connection.query_row(
                "SELECT intent FROM service_background_audit WHERE project=?1",
                [project.to_string()],
                |row| row.get(0),
            )?;
            decode_intent(&bytes)
        };
        let initial = read_intent(&registry)?;
        assert_eq!(
            initial.suspend_until_ms,
            Some(2_000 + REVIEW_AUDIT_SUSPEND_MS)
        );
        assert_eq!(initial.yield_job, Some(job.id));

        // Re-arming defers and preserves suspension and yield.
        assert_eq!(
            registry.arm_existing_lexical_audit(&lease, head, 3_000)?,
            LexicalAuditArm::Deferred
        );
        let after_arm = read_intent(&registry)?;
        assert_eq!(after_arm.suspend_until_ms, initial.suspend_until_ms);
        assert_eq!(after_arm.yield_job, Some(job.id));

        // Intent rewrite via observe_retained_audit_index (changed allowance) preserves both.
        registry.observe_retained_audit_index(&lease, &read, 4_000, 256 << 20)?;
        let after_observe = read_intent(&registry)?;
        assert_eq!(after_observe.allowance, 256 << 20);
        assert_eq!(after_observe.suspend_until_ms, initial.suspend_until_ms);
        assert_eq!(after_observe.yield_job, Some(job.id));

        // Advancing head via retain_lexical_repair_head preserves both.
        let context = registry
            .automatic_audit_context(&lease, job.id)?
            .expect("automatic audit context");
        let successor = CurrentToken {
            sequence: head.sequence + 1,
            digest: Sha256Digest::from_bytes([99; 32]),
            ..head
        };
        registry.retain_lexical_repair_head(&lease, &context, head, successor)?;
        let after_head = read_intent(&registry)?;
        assert_eq!(after_head.head, successor);
        assert_eq!(after_head.suspend_until_ms, initial.suspend_until_ms);
        assert_eq!(after_head.yield_job, Some(job.id));
        Ok(())
    }

    #[test]
    fn yield_is_tied_to_exact_job_for_promote_finish_and_fail() -> Result<()> {
        let (_temp, mut registry, lease, bound) = fixture()?;
        let project = lease.identity().0;
        let (_collection, read) = retained_index(&registry, &lease)?;
        let registration = registry.get(project)?.registration;
        let index_id = IndexId::from_identity(Incarnation::from_bytes([81; 16]));
        registry.connection.execute(
            "INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,'Yield fixture',1,1,0,NULL,0,'complete')",
            params![
                index_id.to_string(),
                project.to_string(),
                registration.root,
                registration.data_root,
                registration.collection
            ],
        )?;

        // (a) User promotes the exact yielding job during the wait -> blocks and is not canceled.
        // First test direct promotion of the running yielding job:
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job_a = enqueue(&mut registry, &lease)?;
        registry.claim_job_id(&lease, job_a.id)?.expect("running a");
        let preempt =
            registry.preempt_automatic_audit_for_index(index_id, 2_000, APPLY_SUSPEND_MS)?;
        assert_eq!(
            preempt,
            AutomaticAuditPreempt::Stopping {
                project,
                job: job_a.id
            }
        );
        assert!(registry.cancellation_requested(job_a.id)?);
        promote(&registry.connection, job_a.id)?;
        assert!(
            !registry.cancellation_requested(job_a.id)?,
            "promoting the exact yielding check must revoke its yield cancellation"
        );
        let observed = registry.observe_yielding_automatic_audit(index_id, project, job_a.id)?;
        let YieldAuditObservation::Blocked(busy) = observed else {
            panic!("promoted check must block folder change, got {observed:?}");
        };
        assert_eq!(busy.jobs.len(), 1);
        assert_eq!(busy.jobs[0].id, job_a.id);
        assert!(!busy.jobs[0].automatic);
        assert!(
            registry
                .preempt_automatic_audit_for_index(index_id, 2_500, APPLY_SUSPEND_MS)
                .unwrap_err()
                .is::<SourceChangeBusy>()
        );
        let drained_a = registry.drained_verify_before_execution(&lease, &bound, job_a.id)?;
        registry.complete_job_with_query_audit_at(
            &lease,
            job_a.id,
            airk_core::service::JobOutcome::Canceled,
            2_600,
            None,
            (
                Some(crate::service::registry::AuditEvidence::Drained(&drained_a)),
                None,
            ),
        )?;
        // Resume after manual cancel, then also verify enqueue(Verify) while a
        // running automatic check is yielding blocks the wait with the user job.
        registry.pause(project, true)?;
        registry.pause(project, false)?;
        registry.clear_automatic_audit_suspension(project, 2_700)?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let rev_a2: i64 = registry.connection.query_row(
            "SELECT revision FROM service_background_audit WHERE project=?1",
            [project.to_string()],
            |row| row.get(0),
        )?;
        let job_a2 = registry.enqueue_automatic_audit(
            project,
            u64::try_from(rev_a2)?,
            Incarnation::from_bytes([72; 16]),
            Incarnation::from_bytes([79; 16]),
            0,
        )?;
        registry
            .claim_job_id(&lease, job_a2.id)?
            .expect("running a2");
        assert_eq!(
            registry.preempt_automatic_audit_for_index(index_id, 2_800, APPLY_SUSPEND_MS)?,
            AutomaticAuditPreempt::Stopping {
                project,
                job: job_a2.id
            }
        );
        let (ns, epoch) = registry.saved_request_epoch()?;
        let user_verify = registry.enqueue(
            project,
            Incarnation::from_bytes([82; 16]),
            &airk_core::service::RequestKey {
                namespace: ns,
                epoch,
                nonce: Incarnation::from_bytes([83; 16]),
            },
            JobKind::Verify,
        )?;
        let YieldAuditObservation::Blocked(busy2) =
            registry.observe_yielding_automatic_audit(index_id, project, job_a2.id)?
        else {
            panic!("user Verify queued during wait must block folder change");
        };
        assert_eq!(busy2.jobs[0].id, user_verify.id);
        assert!(!busy2.jobs[0].automatic);
        registry.cancel_pending(user_verify.id)?;
        let drained_a2 = registry.drained_verify_before_execution(&lease, &bound, job_a2.id)?;
        registry.complete_job_with_query_audit_at(
            &lease,
            job_a2.id,
            airk_core::service::JobOutcome::Canceled,
            2_900,
            None,
            (
                Some(crate::service::registry::AuditEvidence::Drained(
                    &drained_a2,
                )),
                None,
            ),
        )?;
        registry.pause(project, true)?;
        registry.pause(project, false)?;
        registry.clear_automatic_audit_suspension(project, 3_000)?;

        // (b) Yielding automatic check finishes by itself during the wait -> change proceeds and schedule stays due.
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let rev_b: i64 = registry.connection.query_row(
            "SELECT revision FROM service_background_audit WHERE project=?1",
            [project.to_string()],
            |row| row.get(0),
        )?;
        let job_b = registry.enqueue_automatic_audit(
            project,
            u64::try_from(rev_b)?,
            Incarnation::from_bytes([72; 16]),
            Incarnation::from_bytes([80; 16]),
            0,
        )?;
        registry.claim_job_id(&lease, job_b.id)?.expect("running b");
        assert_eq!(
            registry.preempt_automatic_audit_for_index(index_id, 4_000, APPLY_SUSPEND_MS)?,
            AutomaticAuditPreempt::Stopping {
                project,
                job: job_b.id
            }
        );
        let drained_b = registry.drained_verify_before_execution(&lease, &bound, job_b.id)?;
        registry.complete_job_with_query_audit_at(
            &lease,
            job_b.id,
            airk_core::service::JobOutcome::Succeeded { revision: None },
            4_100,
            None,
            (
                Some(crate::service::registry::AuditEvidence::Drained(&drained_b)),
                None,
            ),
        )?;
        assert_eq!(
            registry.observe_yielding_automatic_audit(index_id, project, job_b.id)?,
            YieldAuditObservation::Settled
        );
        registry.clear_automatic_audit_suspension(project, 4_200)?;
        assert_eq!(
            registry.due_automatic_audits(4_200, 8)?.len(),
            1,
            "schedule must stay due when yielding check finishes by itself"
        );

        // (c) Yielding automatic check fails by itself during the wait -> change proceeds and schedule stays due.
        let rev_c: i64 = registry.connection.query_row(
            "SELECT revision FROM service_background_audit WHERE project=?1",
            [project.to_string()],
            |row| row.get(0),
        )?;
        let job_c = registry.enqueue_automatic_audit(
            project,
            u64::try_from(rev_c)?,
            Incarnation::from_bytes([74; 16]),
            Incarnation::from_bytes([75; 16]),
            4_200,
        )?;
        registry.claim_job_id(&lease, job_c.id)?.expect("running c");
        assert_eq!(
            registry.preempt_automatic_audit_for_index(index_id, 5_000, APPLY_SUSPEND_MS)?,
            AutomaticAuditPreempt::Stopping {
                project,
                job: job_c.id
            }
        );
        let drained_c = registry.drained_verify_before_execution(&lease, &bound, job_c.id)?;
        registry.complete_job_with_query_audit_at(
            &lease,
            job_c.id,
            airk_core::service::JobOutcome::Failed {
                code: "transient_io".into(),
            },
            5_100,
            None,
            (
                Some(crate::service::registry::AuditEvidence::Drained(&drained_c)),
                None,
            ),
        )?;
        assert_eq!(
            registry.observe_yielding_automatic_audit(index_id, project, job_c.id)?,
            YieldAuditObservation::Settled
        );
        registry.clear_automatic_audit_suspension(project, 5_200)?;
        assert_eq!(
            registry.due_automatic_audits(5_200, 8)?.len(),
            1,
            "schedule must stay due when yielding check fails by itself"
        );
        Ok(())
    }

    #[test]
    fn process_stop_between_yield_and_apply_recovers_reopened_store_and_keeps_check_due()
    -> Result<()> {
        let (temp, mut registry, lease, bound) = fixture()?;
        let project = lease.identity().0;
        let control_root = temp.path().join("control");
        let (_collection, read) = retained_index(&registry, &lease)?;
        let registration = registry.get(project)?.registration;
        let index_id = IndexId::from_identity(Incarnation::from_bytes([85; 16]));
        registry.connection.execute(
            "INSERT INTO index_definitions VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,'Crash fixture',1,1,0,NULL,0,'complete')",
            params![
                index_id.to_string(),
                project.to_string(),
                registration.root,
                registration.data_root,
                registration.collection
            ],
        )?;

        // Sub-case 1: process stops while check is still running after yield was recorded.
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job = enqueue(&mut registry, &lease)?;
        registry.claim_job_id(&lease, job.id)?.expect("running");
        assert_eq!(
            registry.preempt_automatic_audit_for_index(index_id, 2_000, APPLY_SUSPEND_MS)?,
            AutomaticAuditPreempt::Stopping {
                project,
                job: job.id
            }
        );
        drop(bound);
        drop(lease);
        drop(registry);

        let mut reopened = ServiceRegistry::open(&control_root, Incarnation::from_bytes([86; 16]))?;
        let mut new_lease = ProjectLease::acquire(&control_root, project)?;
        reopened.admit_worker(&mut new_lease)?;
        reopened.recover_committed_jobs(
            &new_lease,
            None,
            crate::service::registry::CommittedScan::Read(None),
        )?;
        assert_eq!(reopened.job(job.id)?.state, JobState::Pending);
        assert!(reopened.cancellation_requested(job.id)?);
        let new_bound = crate::service::data_scope::bind(
            std::path::Path::new(&registration.data_root),
            &control_root,
            reopened.incarnation()?,
        )?;
        reopened
            .claim_job_id(&new_lease, job.id)?
            .expect("reclaimed pending yielding check");
        let drained = reopened.drained_verify_before_execution(&new_lease, &new_bound, job.id)?;
        reopened.complete_job_with_query_audit_at(
            &new_lease,
            job.id,
            airk_core::service::JobOutcome::Canceled,
            3_000,
            None,
            (
                Some(crate::service::registry::AuditEvidence::Drained(&drained)),
                None,
            ),
        )?;
        assert_eq!(
            reopened.due_automatic_audits(3_000, 8)?.len(),
            1,
            "recovered yielding check must remain due immediately after process stop"
        );

        // Sub-case 2: check finished yielding as Canceled, then process stopped before apply.
        let rev2: i64 = reopened.connection.query_row(
            "SELECT revision FROM service_background_audit WHERE project=?1",
            [project.to_string()],
            |row| row.get(0),
        )?;
        let job2 = reopened.enqueue_automatic_audit(
            project,
            u64::try_from(rev2)?,
            Incarnation::from_bytes([76; 16]),
            Incarnation::from_bytes([77; 16]),
            3_000,
        )?;
        reopened
            .claim_job_id(&new_lease, job2.id)?
            .expect("running 2");
        assert_eq!(
            reopened.preempt_automatic_audit_for_index(index_id, 4_000, APPLY_SUSPEND_MS)?,
            AutomaticAuditPreempt::Stopping {
                project,
                job: job2.id
            }
        );
        let drained2 = reopened.drained_verify_before_execution(&new_lease, &new_bound, job2.id)?;
        reopened.complete_job_with_query_audit_at(
            &new_lease,
            job2.id,
            airk_core::service::JobOutcome::Canceled,
            4_100,
            None,
            (
                Some(crate::service::registry::AuditEvidence::Drained(&drained2)),
                None,
            ),
        )?;
        // Still suspended for APPLY_SUSPEND_MS before crash:
        assert!(reopened.due_automatic_audits(4_200, 8)?.is_empty());
        drop(new_bound);
        drop(new_lease);
        drop(reopened);

        let service_lease = crate::service::ServiceLease::acquire(&control_root)?;
        let mut reopened2 =
            ServiceRegistry::open(&control_root, Incarnation::from_bytes([88; 16]))?;
        reopened2.record_service_instance(&service_lease, Incarnation::from_bytes([88; 16]))?;
        assert_eq!(
            reopened2.due_automatic_audits(4_200, 8)?.len(),
            1,
            "reopened database must clear stale apply suspension so automatic check is due"
        );
        Ok(())
    }

    #[test]
    fn automatic_verify_interrupts_inside_sqlite_integrity_step_with_drain_proof_and_no_damage()
    -> Result<()> {
        let (_temp, mut registry, lease, bound) = fixture()?;
        let project = lease.identity().0;
        let (collection, read) = retained_index(&registry, &lease)?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        let job = enqueue(&mut registry, &lease)?;
        registry.claim_job_id(&lease, job.id)?.expect("running");
        let context = registry
            .automatic_audit_context(&lease, job.id)?
            .expect("automatic context");

        let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let stop_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let sql_stop_flag = stop_flag.clone();
        struct ResetHook;
        impl Drop for ResetHook {
            fn drop(&mut self) {
                crate::index::set_verify_snapshot_sql_hook(None);
            }
        }
        let _reset = ResetHook;
        crate::index::set_verify_snapshot_sql_hook(Some(std::sync::Arc::new(move |conn| {
            let _ = entered_tx.send(());
            // Long-running SQL step inside verify_database that can only exit
            // promptly when SQLite's progress_handler interrupts it.
            let _count: i64 = conn.query_row(
                "WITH RECURSIVE cnt(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM cnt WHERE x < 50000000) SELECT count(*) FROM cnt",
                [],
                |row| row.get(0),
            )?;
            Ok(())
        })));

        let stop_signal = stop_flag.clone();
        let stopper = std::thread::spawn(move || {
            entered_rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("verify must enter SQLite integrity step");
            stop_signal.store(true, std::sync::atomic::Ordering::Release);
        });

        let started = std::time::Instant::now();
        let owner = collection.integrity_owner(&registry, &lease, &bound)?;
        owner.anchor(&read)?;
        let store = collection.selected_store()?;
        let mut writer = store.lock()?;
        let Err(error) = owner.verify_automatic_turn_with_stop(
            &mut writer,
            &context,
            32,
            512 << 20,
            2_000,
            || {
                ensure!(
                    !stop_flag.load(std::sync::atomic::Ordering::Acquire),
                    "canceled"
                );
                Ok(())
            },
            Some(std::sync::Arc::new(move || {
                sql_stop_flag.load(std::sync::atomic::Ordering::Acquire)
            })),
        ) else {
            anyhow::bail!("verify_automatic_turn_with_stop should have interrupted inside SQLite");
        };
        let elapsed = started.elapsed();
        stopper.join().expect("stopper thread");

        assert!(
            elapsed < std::time::Duration::from_secs(3),
            "SQLite integrity step should interrupt promptly, took {elapsed:?}"
        );
        assert!(
            !error.is::<crate::current::PrivateIntegrityFailure>(),
            "interruption must never be misclassified as corruption: {error:#}"
        );
        let drained = error
            .downcast_ref::<crate::service::registry::AuditDrainProof>()
            .expect("interrupted verify turn must carry AuditDrainProof");
        assert!(registry.recorded_integrity_damage(&lease)?.is_empty());
        let settled = registry.complete_job_with_query_audit_at(
            &lease,
            job.id,
            airk_core::service::JobOutcome::Canceled,
            2_100,
            None,
            (
                Some(crate::service::registry::AuditEvidence::Drained(drained)),
                None,
            ),
        )?;
        assert_eq!(settled.state, JobState::Canceled);
        assert_eq!(registry.integrity_audit_veto(&lease)?, None);
        let _ = project;
        Ok(())
    }

    #[test]
    fn live_suspension_blocks_waiting_automatic_check_claim_and_survives_worker_join() -> Result<()>
    {
        let (temp, mut registry, lease, _bound) = fixture()?;
        let project = lease.identity().0;
        let (_collection, read) = retained_index(&registry, &lease)?;
        let index_id = IndexId::from_identity(Incarnation::from_bytes([181; 16]));
        registry.connection.execute(
            "INSERT INTO index_definitions VALUES(?1,?2,?2,'src','data','collections-1.4','col','A1',1,1,0,NULL,0,'complete')",
            params![index_id.to_string(), project.to_string()],
        )?;
        registry.observe_retained_audit_index(&lease, &read, 0, 512 << 20)?;
        // Enqueue a due automatic Verify BEFORE review.
        let waiting_auto = enqueue(&mut registry, &lease)?;
        assert_eq!(registry.job(waiting_auto.id)?.state, JobState::Pending);

        // Suspend for review using current wall-clock ms so SQLite unixepoch() sees live suspension.
        let now_ms = crate::service::registry::maintenance::clock_ms()?;
        registry.suspend_automatic_audit_for_index(index_id, now_ms, REVIEW_AUDIT_SUSPEND_MS)?;

        // Worker joining the running service (no interrupted running job) must keep live suspension.
        let control_root = registry.root.clone();
        drop(lease);
        let mut lease = ProjectLease::acquire(&control_root, project)?;
        registry.admit_worker(&mut lease)?;
        registry.recover_committed_jobs(
            &lease,
            None,
            crate::service::registry::CommittedScan::Read(None),
        )?;

        // Assert directly after worker join, BEFORE calling preempt_automatic_audit_for_index,
        // so any regression that cleared suspension on join fails immediately (A1/R6).
        assert!(
            registry.claim_job(&lease)?.is_none(),
            "live suspension after worker join must block general claim before preempt re-arms it"
        );
        assert!(
            registry.claim_job_id(&lease, waiting_auto.id)?.is_none(),
            "live suspension after worker join must block exact claim before preempt re-arms it"
        );

        // Preempt before preparing fence also keeps the waiting automatic check ineligible.
        assert_eq!(
            registry.preempt_automatic_audit_for_index(index_id, now_ms, APPLY_SUSPEND_MS)?,
            AutomaticAuditPreempt::Ready {
                project: Some(project)
            }
        );
        assert!(
            registry.claim_job(&lease)?.is_none(),
            "live suspension after preempt must block general claim of waiting automatic check"
        );
        assert!(
            registry.claim_job_id(&lease, waiting_auto.id)?.is_none(),
            "live suspension after preempt must block exact claim of waiting automatic check"
        );

        // A manual Verify job MUST remain eligible even while automatic checks are suspended.
        let (ns, epoch) = registry.saved_request_epoch()?;
        let manual = registry.enqueue(
            project,
            Incarnation::from_bytes([182; 16]),
            &airk_core::service::RequestKey {
                namespace: ns,
                epoch,
                nonce: Incarnation::from_bytes([183; 16]),
            },
            JobKind::Verify,
        )?;
        let claimed = registry.claim_job(&lease)?;
        assert_eq!(
            claimed.as_ref().map(|job| job.id),
            Some(manual.id),
            "manual Verify must stay eligible while automatic checks are suspended"
        );
        let _ = temp;
        Ok(())
    }

    #[test]
    fn damaged_audit_row_does_not_block_service_start_or_healthy_due_audits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("control");
        std::fs::create_dir_all(&root)?;
        for name in [
            "src-good",
            "data-good",
            "src-bad1",
            "data-bad1",
            "src-bad2",
            "data-bad2",
        ] {
            std::fs::create_dir_all(temp.path().join(name))?;
        }
        let mut registry = ServiceRegistry::open(&root, Incarnation::from_bytes([190; 16]))?;

        let healthy = ProjectRegistration::new(
            temp.path().join("src-good").to_str().unwrap().into(),
            temp.path().join("data-good").to_str().unwrap().into(),
            "good".into(),
        )?;
        let bad_schema = ProjectRegistration::new(
            temp.path().join("src-bad1").to_str().unwrap().into(),
            temp.path().join("data-bad1").to_str().unwrap().into(),
            "bad1".into(),
        )?;
        let bad_json = ProjectRegistration::new(
            temp.path().join("src-bad2").to_str().unwrap().into(),
            temp.path().join("data-bad2").to_str().unwrap().into(),
            "bad2".into(),
        )?;
        for reg in [&healthy, &bad_schema, &bad_json] {
            registry.register(reg)?;
        }

        let valid_suspended = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "head": {
                "incarnation": Incarnation::from_bytes([191; 16]),
                "sequence": 0,
                "digest": Sha256Digest::from_bytes([192; 32])
            },
            "allowance": 512u64 << 20,
            "suspend_until_ms": u64::MAX / 4
        }))?;
        registry.connection.execute(
            "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
             VALUES(?1,1,0,NULL,0,0,?2,NULL,NULL,0)",
            params![healthy.binding.to_string(), valid_suspended],
        )?;
        registry.connection.execute(
            "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
             VALUES(?1,1,0,NULL,0,0,?2,NULL,NULL,0)",
            params![bad_schema.binding.to_string(), b"{}".as_slice()],
        )?;
        registry.connection.execute(
            "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
             VALUES(?1,1,0,NULL,0,0,?2,NULL,NULL,0)",
            params![bad_json.binding.to_string(), b"{broken".as_slice()],
        )?;

        let service_lease = crate::service::ServiceLease::acquire(&root)?;
        registry.record_service_instance(&service_lease, Incarnation::from_bytes([193; 16]))?;

        // Damaged bytes must remain untouched (never rewritten).
        let raw_schema: Vec<u8> = registry.connection.query_row(
            "SELECT intent FROM service_background_audit WHERE project=?1",
            [bad_schema.binding.to_string()],
            |row| row.get(0),
        )?;
        let raw_json: Vec<u8> = registry.connection.query_row(
            "SELECT intent FROM service_background_audit WHERE project=?1",
            [bad_json.binding.to_string()],
            |row| row.get(0),
        )?;
        assert_eq!(raw_schema, b"{}");
        assert_eq!(raw_json, b"{broken");

        // S1: a damaged syntax-valid wrong-schema row (`{}`) with an ALREADY-QUEUED automatic
        // Verify job must also be refused by both selection (`claim_job`) and exact claim
        // (`claim_job_id`), leaving attempts and raw bytes untouched while healthy folders run.
        let bad_queued_src = temp.path().join("src-bad-queued");
        let bad_queued_data = temp.path().join("data-bad-queued");
        std::fs::create_dir_all(&bad_queued_src)?;
        std::fs::create_dir_all(&bad_queued_data)?;
        let bad_queued = ProjectRegistration::new(
            bad_queued_src.to_str().unwrap().into(),
            bad_queued_data.to_str().unwrap().into(),
            "bad-queued".into(),
        )?;
        registry.register(&bad_queued)?;
        let queued_job_id = Sha256Digest::from_bytes([194; 32]);
        registry.connection.execute(
            "INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?1,?2,'verify','pending',0,0)",
            params![queued_job_id.to_string(), bad_queued.binding.to_string()],
        )?;
        registry.connection.execute(
            "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
             VALUES(?1,1,1,?2,0,0,?3,NULL,NULL,0)",
            params![
                bad_queued.binding.to_string(),
                queued_job_id.to_string(),
                b"{}".as_slice()
            ],
        )?;
        let mut bad_lease = ProjectLease::acquire(&root, bad_queued.binding)?;
        registry.admit_worker(&mut bad_lease)?;
        assert!(
            registry.claim_job(&bad_lease)?.is_none(),
            "general claim must refuse queued automatic Verify with damaged intent"
        );
        assert!(
            registry.claim_job_id(&bad_lease, queued_job_id)?.is_none(),
            "exact claim must refuse queued automatic Verify with damaged intent"
        );
        let queued_after = registry.job(queued_job_id)?;
        assert_eq!(queued_after.state, JobState::Pending);
        assert_eq!(queued_after.attempts, 0);
        let raw_queued: Vec<u8> = registry.connection.query_row(
            "SELECT intent FROM service_background_audit WHERE project=?1",
            [bad_queued.binding.to_string()],
            |row| row.get(0),
        )?;
        assert_eq!(raw_queued, b"{}");

        // B7: a damaged row with `{"version":1}` (passes SQL version check, fails typed decode)
        // must NOT be selected by pending_projects, pending_project_page, next_pending_job,
        // claim_job or claim_job_id, must NOT hold back a later valid job on the same folder
        // or an adjacent healthy folder, and must keep its damaged bytes untouched.
        let v1_src = temp.path().join("src-bad-v1");
        let v1_data = temp.path().join("data-bad-v1");
        let adj_src = temp.path().join("src-healthy-adj");
        let adj_data = temp.path().join("data-healthy-adj");
        std::fs::create_dir_all(&v1_src)?;
        std::fs::create_dir_all(&v1_data)?;
        std::fs::create_dir_all(&adj_src)?;
        std::fs::create_dir_all(&adj_data)?;
        let bad_v1 = ProjectRegistration::new(
            v1_src.to_str().unwrap().into(),
            v1_data.to_str().unwrap().into(),
            "bad-v1".into(),
        )?;
        let healthy_adj = ProjectRegistration::new(
            adj_src.to_str().unwrap().into(),
            adj_data.to_str().unwrap().into(),
            "healthy-adj".into(),
        )?;
        registry.register(&bad_v1)?;
        registry.register(&healthy_adj)?;
        let bad_v1_job = Sha256Digest::from_bytes([195; 32]);
        registry.connection.execute(
            "INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?1,?2,'verify','pending',0,0)",
            params![bad_v1_job.to_string(), bad_v1.binding.to_string()],
        )?;
        registry.connection.execute(
            "INSERT INTO service_background_audit(project,revision,campaign,job,parked,manual,intent,coverage,blocked,next_ms)
             VALUES(?1,1,1,?2,0,0,?3,NULL,NULL,0)",
            params![
                bad_v1.binding.to_string(),
                bad_v1_job.to_string(),
                br#"{"version":1}"#.as_slice()
            ],
        )?;
        // Enqueue a valid job on the adjacent healthy folder AFTER the damaged row.
        let adj_job = registry.enqueue_internal(
            healthy_adj.binding,
            Incarnation::from_bytes([196; 16]),
            JobKind::Index,
            Incarnation::from_bytes([197; 16]),
        )?;
        // Selectors with limit=1 must skip bad_v1 and return healthy_adj!
        assert_eq!(
            registry.pending_projects(1)?,
            vec![healthy_adj.binding],
            "B7: damaged version-1 row must not occupy pending_projects page slot"
        );
        let page = registry.pending_project_page(None, 32)?;
        assert!(
            !page.contains(&bad_v1.binding),
            "B7: damaged version-1 row must not appear in pending_project_page"
        );
        assert!(page.contains(&healthy_adj.binding));
        assert!(
            registry.next_pending_job(bad_v1.binding)?.is_none(),
            "B7: next_pending_job must skip damaged version-1 row"
        );
        let mut v1_lease = ProjectLease::acquire(&root, bad_v1.binding)?;
        registry.admit_worker(&mut v1_lease)?;
        assert!(registry.claim_job(&v1_lease)?.is_none());
        assert!(registry.claim_job_id(&v1_lease, bad_v1_job)?.is_none());

        // Enqueue a valid Index job on bad_v1 AFTER the damaged row -> selectors & claim_job
        // must find and claim the later valid job without being blocked by the damaged row!
        let later_valid = registry.enqueue_internal(
            bad_v1.binding,
            Incarnation::from_bytes([198; 16]),
            JobKind::Index,
            Incarnation::from_bytes([199; 16]),
        )?;
        assert_eq!(
            registry.next_pending_job(bad_v1.binding)?.map(|j| j.id),
            Some(later_valid.id),
            "B7: damaged version-1 row must not hold back later valid job on same folder"
        );
        assert!(registry.pending_projects(32)?.contains(&bad_v1.binding));
        assert!(
            registry
                .pending_project_page(None, 32)?
                .contains(&bad_v1.binding)
        );
        let claimed_later = registry
            .claim_job(&v1_lease)?
            .expect("B7: claim_job must skip damaged version-1 row and claim later Index job");
        assert_eq!(claimed_later.id, later_valid.id);
        // Damaged job and bytes stay completely untouched.
        assert_eq!(registry.job(bad_v1_job)?.state, JobState::Pending);
        assert_eq!(registry.job(bad_v1_job)?.attempts, 0);
        let raw_v1: Vec<u8> = registry.connection.query_row(
            "SELECT intent FROM service_background_audit WHERE project=?1",
            [bad_v1.binding.to_string()],
            |row| row.get(0),
        )?;
        assert_eq!(raw_v1, br#"{"version":1}"#);
        let _ = adj_job;

        // Healthy project's suspension was cleared and is due; damaged rows are excluded.
        let now_ms = crate::service::registry::maintenance::clock_ms()?;
        let due = registry.due_automatic_audits(now_ms, 8)?;
        assert_eq!(
            due.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
            vec![healthy.binding],
            "only healthy folder should be due; damaged rows must stay refused"
        );
        Ok(())
    }
}

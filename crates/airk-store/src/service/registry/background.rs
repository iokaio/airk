// SPDX-License-Identifier: Apache-2.0
//! Durable phase continuations independent of the finite public job queue.
use super::ServiceRegistry;
use crate::service::ProjectLease;
use airk_core::service::ProjectBinding;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior, params};

pub(super) mod audit;

/// The one saved continuation is a source pass that no job has accepted yet.
pub(super) fn set(connection: &Connection, project: ProjectBinding, pending: bool) -> Result<()> {
    connection.execute(
        "INSERT OR IGNORE INTO service_background VALUES(?1,0,0)",
        [project.to_string()],
    )?;
    let (current, revision): (bool, i64) = connection.query_row(
        "SELECT source_pending,revision FROM service_background WHERE project=?1",
        [project.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if current != pending {
        ensure!(
            revision < i64::MAX,
            "background continuation revision exhausted"
        );
        ensure!(connection.execute("UPDATE service_background SET source_pending=?1,revision=revision+1 WHERE project=?2 AND revision=?3",params![pending, project.to_string(), revision])?==1,"background continuation changed");
    }
    Ok(())
}

/// Called inside job acceptance, after insertion/join. Failure rolls back both
/// the request receipt and debit, preserving the next unaccepted continuation.
pub(super) fn debit(
    connection: &Connection,
    project: ProjectBinding,
    revision: u64,
    job: airk_core::identity::Sha256Digest,
) -> Result<()> {
    let expected = i64::try_from(revision)?;
    ensure!(
        expected < i64::MAX,
        "background continuation revision exhausted"
    );
    let eligible:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM service_background b JOIN projects p ON p.binding=b.project WHERE b.project=?1 AND b.revision=?2 AND b.source_pending=1 AND p.paused=0 AND p.registered=1 AND NOT EXISTS(SELECT 1 FROM service_jobs j WHERE j.project=b.project AND j.id<>?3 AND j.state IN('pending','running') AND NOT EXISTS(SELECT 1 FROM service_background_audit a WHERE a.job=j.id AND a.manual=0 AND j.state='pending')))",params![project.to_string(),expected,job.to_string()],|row|row.get(0))?;
    ensure!(eligible, "background continuation is no longer eligible");
    set(connection, project, false)
}

impl ServiceRegistry {
    /// Exact retained phase intent, including paused or presently ineligible
    /// work. A scheduler's empty due page is not evidence of quiescence.
    pub fn project_background_pending(&self, project: ProjectBinding) -> Result<bool> {
        self.get(project)?;
        Ok(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM service_background WHERE project=?1 AND source_pending=1)",
            [project.to_string()],
            |row| row.get(0),
        )?)
    }

    /// Whether the first source pass of a reviewed folder is still owed. Only
    /// then may a worker start create the reserved storage: after one completed
    /// pass, missing storage is a loss and is never created again.
    pub fn project_setup_pending(&self, project: ProjectBinding) -> Result<bool> {
        Ok(self.connection.query_row("SELECT (EXISTS(SELECT 1 FROM service_background WHERE project=?1 AND source_pending=1) OR EXISTS(SELECT 1 FROM service_jobs WHERE project=?1 AND kind='index' AND state IN('pending','running'))) AND NOT EXISTS(SELECT 1 FROM service_watch WHERE project=?1 AND (indexed>0 OR last_reconciled_ms IS NOT NULL))",[project.to_string()],|row|row.get(0))?)
    }

    /// The lock-bearing native owner records the next phase before completing
    /// its current job. Queue saturation cannot discard this bounded intent.
    pub fn set_background_pending(&mut self, lease: &ProjectLease, pending: bool) -> Result<()> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        super::jobs::worker_epoch(&transaction, &self.root, lease)?;
        set(&transaction, lease.identity().0, pending)?;
        transaction.commit()?;
        Ok(())
    }
    pub fn due_background_jobs(
        &self,
        after: Option<ProjectBinding>,
        limit: usize,
    ) -> Result<Vec<(ProjectBinding, u64)>> {
        ensure!(
            (1..=32).contains(&limit),
            "invalid background continuation page bound"
        );
        let mut statement = self.connection.prepare("SELECT b.project,b.revision FROM service_background b JOIN projects p ON p.binding=b.project WHERE b.project>?1 AND p.paused=0 AND p.registered=1 AND b.source_pending=1 AND NOT EXISTS(SELECT 1 FROM service_jobs j WHERE j.project=b.project AND j.state IN('pending','running') AND NOT EXISTS(SELECT 1 FROM service_background_audit a WHERE a.job=j.id AND a.manual=0 AND j.state='pending')) ORDER BY b.project LIMIT ?2")?;
        let rows = statement.query_map(
            params![
                after.map(|id| id.to_string()).unwrap_or_default(),
                limit as i64,
            ],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )?;
        rows.map(|row| {
            let (project, revision) = row?;
            Ok((
                project.parse()?,
                u64::try_from(revision).context("invalid background continuation revision")?,
            ))
        })
        .collect()
    }
    pub fn has_background_work(&self) -> Result<bool> {
        Ok(self.connection.query_row("SELECT EXISTS(SELECT 1 FROM service_background b JOIN projects p ON p.binding=b.project WHERE p.paused=0 AND p.registered=1 AND b.source_pending=1)",[],|row|row.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        service::{JobKind, JobOutcome, JobState, ProjectRegistration, RequestKey},
    };
    fn nonce(value: u16) -> Incarnation {
        let mut bytes = [0u8; 16];
        bytes[..2].copy_from_slice(&value.to_le_bytes());
        Incarnation::from_bytes(bytes)
    }
    fn fixture() -> Result<(tempfile::TempDir, ServiceRegistry, ProjectLease)> {
        let root = tempfile::tempdir()?;
        let mut registry = ServiceRegistry::open(root.path(), nonce(1))?;
        let project = ProjectRegistration::new(
            "/background-source".into(),
            "/background-data".into(),
            "background".into(),
        )?;
        registry.register(&project)?;
        let mut lease = ProjectLease::acquire(root.path(), project.binding)?;
        registry.admit_worker(&mut lease)?;
        Ok((root, registry, lease))
    }
    fn job_kinds(registry: &ServiceRegistry) -> Result<Vec<String>> {
        Ok(registry
            .connection
            .prepare("SELECT kind FROM service_jobs ORDER BY seq")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
    #[test]
    fn exact_project_intent_observation_keeps_paused_and_delayed_work_visible() -> Result<()> {
        let (root, mut registry, lease) = fixture()?;
        let project = lease.identity().0;
        let other = ProjectRegistration::new(
            "/other-source".into(),
            "/other-state".into(),
            "other".into(),
        )?;
        registry.register(&other)?;
        assert!(!registry.project_background_pending(project)?);
        registry.set_background_pending(&lease, true)?;
        registry.pause(project, true)?;
        assert!(registry.due_background_jobs(None, 32)?.is_empty());
        assert!(!registry.has_background_work()?);
        assert!(registry.project_background_pending(project)?);
        assert!(!registry.project_background_pending(other.binding)?);
        let reader = ServiceRegistry::open_saved(root.path())?;
        assert!(reader.project_background_pending(project)?);
        assert!(!reader.project_background_pending(other.binding)?);
        drop(reader);
        registry.set_background_pending(&lease, false)?;
        assert!(!registry.project_background_pending(project)?);
        registry.pause(project, false)?;
        let (namespace, epoch) = registry.request_epoch()?;
        let caller = nonce(9);
        let held = registry.enqueue(
            project,
            caller,
            &RequestKey {
                namespace,
                epoch,
                nonce: caller,
            },
            JobKind::Inspect,
        )?;
        registry.set_background_pending(&lease, true)?;
        assert!(
            registry.due_background_jobs(None, 32)?.is_empty(),
            "accepted inspection delays background admission"
        );
        assert!(registry.project_background_pending(project)?);
        assert_eq!(registry.job(held.id)?.state, JobState::Pending);
        Ok(())
    }
    /// The 1.9.201 test found that approving a folder still queued a job of a
    /// retired kind, which then failed as `retired_vector_job`.
    #[test]
    fn an_approved_folder_queues_one_source_pass_and_no_other_job() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut registry = ServiceRegistry::open(root.path(), nonce(1))?;
        let registration =
            ProjectRegistration::new("/setup-source".into(), "/setup-data".into(), "setup".into())?;
        let project = registration.binding;
        registry.register_with_setup(&registration, Some(false))?;
        assert!(!registry.watch(project)?.observation.enabled);
        assert!(registry.project_setup_pending(project)?);
        registry.register_with_setup(&registration, Some(true))?;
        assert!(
            !registry.watch(project)?.observation.enabled,
            "repeat registration preserves settings"
        );
        registry.pause(project, true)?;
        assert!(registry.due_background_jobs(None, 32)?.is_empty());
        registry.pause(project, false)?;
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(2))?;
        let due = registry.due_background_jobs(None, 32)?;
        assert_eq!(due.len(), 1);
        let (bound, revision) = due[0];
        assert_eq!(bound, project);
        let setup = registry.enqueue_background_job(project, revision, nonce(3), nonce(4))?;
        assert_eq!(
            registry
                .enqueue_background_job(project, revision, nonce(3), nonce(4))?
                .id,
            setup.id
        );
        assert!(registry.due_background_jobs(None, 32)?.is_empty());
        let mut lease = ProjectLease::acquire(root.path(), project)?;
        registry.admit_worker(&mut lease)?;
        registry
            .claim_job_id(&lease, setup.id)?
            .context("setup claim")?;
        registry.complete_job(
            &lease,
            setup.id,
            JobOutcome::Failed {
                code: "source_unavailable".into(),
            },
        )?;
        assert!(registry.due_background_jobs(None, 32)?.is_empty());
        assert_eq!(job_kinds(&registry)?, ["index"]);
        assert!(!registry.project_setup_pending(project)?);
        registry.register_with_setup(&registration, Some(false))?;
        assert!(
            !registry.project_setup_pending(project)?,
            "reopening cannot restart an accepted setup"
        );
        Ok(())
    }
    #[test]
    fn continuation_survives_restart_and_acceptance_debits_it_atomically() -> Result<()> {
        let (root, mut registry, lease) = fixture()?;
        let project = lease.identity().0;
        let source = registry.enqueue_internal(project, nonce(2), JobKind::Index, nonce(3))?;
        registry
            .claim_job_id(&lease, source.id)?
            .context("source claim missing")?;
        registry.set_background_pending(&lease, true)?;
        assert!(registry.due_background_jobs(None, 32)?.is_empty());
        registry.complete_job(&lease, source.id, JobOutcome::Succeeded { revision: None })?;
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(4))?;
        let [(bound, revision)] = registry
            .due_background_jobs(None, 32)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("missing saved continuation"))?;
        assert_eq!(bound, project);
        let job = registry.enqueue_background_job(project, revision, nonce(2), nonce(5))?;
        assert_eq!((job.kind, job.state), (JobKind::Index, JobState::Pending));
        assert!(!registry.has_background_work()?);
        registry.set_background_pending(&lease, true)?;
        let replay = registry.enqueue_background_job(project, revision, nonce(2), nonce(5))?;
        assert_eq!(replay.id, job.id);
        assert!(registry.has_background_work()?, "a replay kept newer work");
        Ok(())
    }
    #[test]
    fn stale_pages_pause_and_other_accepted_work_preserve_the_saved_intent() -> Result<()> {
        let (_root, mut registry, lease) = fixture()?;
        let project = lease.identity().0;
        registry.set_background_pending(&lease, true)?;
        let stale = registry.due_background_jobs(None, 1)?[0];
        registry.set_background_pending(&lease, false)?;
        registry.set_background_pending(&lease, true)?;
        assert!(
            registry
                .enqueue_background_job(project, stale.1, nonce(2), nonce(3))
                .is_err()
        );
        assert!(registry.pending_projects(32)?.is_empty());
        let due = registry.due_background_jobs(None, 1)?[0];
        let foreign = registry.enqueue_internal(project, nonce(2), JobKind::Inspect, nonce(4))?;
        assert!(
            registry
                .enqueue_background_job(project, due.1, nonce(2), nonce(5))
                .is_err()
        );
        registry.claim_job_id(&lease, foreign.id)?;
        registry.complete_job(&lease, foreign.id, JobOutcome::Succeeded { revision: None })?;
        registry.enqueue_background_job(project, due.1, nonce(2), nonce(6))?;
        assert!(!registry.has_background_work()?);
        Ok(())
    }
    #[test]
    fn project_lease_fencing_and_page_bounds_apply_before_mutation() -> Result<()> {
        let (_root, mut registry, lease) = fixture()?;
        assert!(registry.due_background_jobs(None, 33).is_err());
        assert!(registry.due_background_jobs(None, 0).is_err());
        let (_other, _, foreign) = fixture()?;
        assert!(registry.set_background_pending(&foreign, true).is_err());
        registry.connection.execute(
            "UPDATE projects SET epoch=epoch+1 WHERE binding=?1",
            [lease.identity().0.to_string()],
        )?;
        assert!(registry.set_background_pending(&lease, true).is_err());
        assert!(!registry.has_background_work()?);
        Ok(())
    }
    #[test]
    fn late_cancellation_keeps_committed_source_success_and_later_source_work() -> Result<()> {
        let (_root, mut registry, lease) = fixture()?;
        let project = lease.identity().0;
        let source = registry.enqueue_internal(project, nonce(2), JobKind::Index, nonce(3))?;
        registry.claim_job_id(&lease, source.id)?;
        registry.set_background_pending(&lease, true)?;
        registry.request_cancellation(source.id)?;
        let receipt =
            registry.complete_job(&lease, source.id, JobOutcome::Succeeded { revision: None })?;
        assert_eq!(receipt.state, JobState::Succeeded);
        assert_eq!(
            registry.due_background_jobs(None, 1)?.len(),
            1,
            "later source work was discarded"
        );
        Ok(())
    }
    /// Two accepted jobs run in the order they were accepted, whichever kind
    /// comes first. This kept from the vector priority tests that were removed.
    #[test]
    fn two_accepted_jobs_keep_their_queue_order() -> Result<()> {
        for kinds in [
            [JobKind::Inspect, JobKind::Index],
            [JobKind::Index, JobKind::Inspect],
        ] {
            let (_root, mut registry, lease) = fixture()?;
            let project = lease.identity().0;
            let first = registry.enqueue_internal(project, nonce(2), kinds[0], nonce(4))?;
            let second = registry.enqueue_internal(project, nonce(2), kinds[1], nonce(5))?;
            assert_eq!(registry.next_pending_job(project)?.unwrap().id, first.id);
            let claimed = registry.claim_job(&lease)?.context("first claim missing")?;
            assert_eq!(claimed.id, first.id, "{kinds:?}");
            registry.complete_job(&lease, first.id, JobOutcome::Succeeded { revision: None })?;
            assert_eq!(registry.next_pending_job(project)?.unwrap().id, second.id);
            let claimed = registry
                .claim_job(&lease)?
                .context("second claim missing")?;
            assert_eq!(claimed.id, second.id, "{kinds:?}");
        }
        Ok(())
    }
    #[test]
    fn manual_source_claim_joins_prior_intent_and_preserves_later_requests() -> Result<()> {
        let (_root, mut registry, lease) = fixture()?;
        let project = lease.identity().0;
        registry.set_background_pending(&lease, true)?;
        let source = registry.enqueue_internal(project, nonce(2), JobKind::Index, nonce(3))?;
        registry.claim_job_id(&lease, source.id)?;
        assert!(
            !registry.has_background_work()?,
            "manual source claim left duplicate automatic work"
        );
        registry.set_background_pending(&lease, true)?;
        registry.complete_job(&lease, source.id, JobOutcome::Succeeded { revision: None })?;
        assert_eq!(registry.due_background_jobs(None, 1)?.len(), 1);
        Ok(())
    }
    #[test]
    fn a_watched_folder_is_due_only_while_its_state_and_budget_allow_it() -> Result<()> {
        for condition in [
            "enabled=0",
            "indexed=requested",
            "blocked_revision=requested",
            "next_ms=101",
        ] {
            let (_root, mut registry, lease) = fixture()?;
            let project = lease.identity().0;
            registry.configure_watch(project, true)?;
            assert_eq!(registry.due_source_projects(None, 100, 1)?.len(), 1);
            registry.connection.execute(
                &format!("UPDATE service_watch SET {condition} WHERE project=?1"),
                [project.to_string()],
            )?;
            assert!(
                registry.due_source_projects(None, 100, 1)?.is_empty(),
                "{condition}"
            );
            assert_eq!(
                registry.due_source_projects(None, 101, 1)?.len(),
                usize::from(condition == "next_ms=101")
            );
        }
        // Decision 199: source_backoff:{project} delays until next_ms regardless of step count,
        // using the exact production row written by `advance_source_backoff`.
        for step in [1_u32, 3, 7] {
            let (_root, mut registry, lease) = fixture()?;
            let project = lease.identity().0;
            registry.configure_watch(project, true)?;
            let state =
                serde_json::to_string(&crate::service::registry::recovery::SourceBackoff {
                    kind: crate::service::registry::recovery::SourceBackoffKind::Failure,
                    step,
                    last_ms: 50,
                })?;
            registry.connection.execute(
                "INSERT INTO service_recovery_budget VALUES(?1,?2,0,101,50,0)",
                params![format!("source_backoff:{project}"), state],
            )?;
            assert!(registry.due_source_projects(None, 100, 1)?.is_empty());
            assert_eq!(registry.due_source_projects(None, 101, 1)?.len(), 1);
        }
        // Legacy 1.10.2 `source:{project}` row alone still delays until next_ms (even with
        // failures = 3, which no longer permanently stops automatic retries under Decision 199).
        for failures in [1_u32, 3] {
            let (_root, mut registry, lease) = fixture()?;
            let project = lease.identity().0;
            registry.configure_watch(project, true)?;
            registry.connection.execute(
                "INSERT INTO service_recovery_budget VALUES(?1,'test',?2,101,0,0)",
                params![format!("source:{project}"), failures],
            )?;
            assert!(registry.due_source_projects(None, 100, 1)?.is_empty());
            assert_eq!(registry.due_source_projects(None, 101, 1)?.len(), 1);
        }
        let (_root, mut registry, lease) = fixture()?;
        let project = lease.identity().0;
        registry.configure_watch(project, true)?;
        registry.pause(project, true)?;
        assert!(registry.due_source_projects(None, 100, 32)?.is_empty());
        registry.pause(project, false)?;
        registry.connection.execute(
            "UPDATE projects SET registered=0 WHERE binding=?1",
            [project.to_string()],
        )?;
        assert!(registry.due_source_projects(None, 100, 32)?.is_empty());
        Ok(())
    }
    #[test]
    fn full_public_queue_cannot_drop_a_saved_continuation() -> Result<()> {
        let (root, mut registry, lease) = fixture()?;
        let project = lease.identity().0;
        registry.set_background_pending(&lease, true)?;
        let filler = ProjectRegistration::new(
            "/background-filler".into(),
            "/background-filler-data".into(),
            "filler".into(),
        )?;
        registry.register(&filler)?;
        let transaction = registry.connection.transaction()?;
        let first = Sha256Digest::from_bytes([0; 32]);
        for n in 0u32..1024 {
            let mut bytes = [0u8; 32];
            bytes[..4].copy_from_slice(&n.to_le_bytes());
            transaction.execute("INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?1,?2,'verify','pending',0,0)",params![Sha256Digest::from_bytes(bytes).to_string(),filler.binding.to_string()])?;
        }
        transaction.commit()?;
        let due = registry.due_background_jobs(None, 1)?[0];
        assert!(
            registry
                .enqueue_background_job(project, due.1, nonce(2), nonce(3))
                .is_err()
        );
        drop(registry);
        let mut registry = ServiceRegistry::open(root.path(), nonce(4))?;
        assert!(registry.has_background_work()?);
        registry.connection.execute(
            "UPDATE service_jobs SET state='succeeded',outcome=?1 WHERE id=?2",
            params![
                serde_json::to_vec(&JobOutcome::Succeeded { revision: None })?,
                first.to_string()
            ],
        )?;
        // Retirement can rotate the public request epoch. The unaccepted intent
        // remains available for a fresh internal key after that rotation.
        if registry
            .enqueue_background_job(project, due.1, nonce(2), nonce(5))
            .is_err()
        {
            assert!(registry.has_background_work()?);
            registry.enqueue_background_job(project, due.1, nonce(2), nonce(6))?;
        }
        assert!(!registry.has_background_work()?);
        Ok(())
    }
}

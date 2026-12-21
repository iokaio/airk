// SPDX-License-Identifier: Apache-2.0
//! An owner commits a scan and is gone before it settles the job. The next
//! owner cannot read the stored check at first.
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_freshness::{Reconciliation, RefreshAttempt},
    service::{JobOutcome, JobState, ProjectRegistration},
};

struct Folder {
    _owner: tempfile::TempDir,
    runtime: std::path::PathBuf,
    root: std::path::PathBuf,
    project: airk_core::service::ProjectBinding,
    kernel: Kernel,
    registry: ServiceRegistry,
}

fn nonce(value: u8) -> Incarnation {
    Incarnation::from_bytes([value; 16])
}

impl Folder {
    fn new() -> Result<Self> {
        let owner = airk_host::test_support::tempdir()?;
        let base = owner.path().canonicalize()?;
        let (runtime, root, data) = (base.join("run"), base.join("source"), base.join("data"));
        for directory in [&runtime, &root, &data] {
            std::fs::create_dir(directory)?;
        }
        std::fs::write(root.join("a.txt"), "alpha\n")?;
        let registration = ProjectRegistration::new(
            root.to_str().context("root")?.into(),
            data.to_str().context("data")?.into(),
            "one".into(),
        )?;
        let mut registry = ServiceRegistry::open(&runtime, nonce(1))?;
        registry.register(&registration)?;
        Ok(Self {
            _owner: owner,
            kernel: Kernel::open_service_collection(&root, Some(data), "one")?,
            project: registration.binding,
            runtime,
            root,
            registry,
        })
    }

    /// A new owner of the folder. The one before it must be gone.
    fn owner(&mut self) -> Result<ProjectLease> {
        let mut lease = ProjectLease::acquire(&self.runtime, self.project)?;
        self.registry.admit_worker(&mut lease)?;
        Ok(lease)
    }

    /// Claim a new job and commit its scan. The job is not settled.
    fn commit(&mut self, lease: &ProjectLease, key: u8) -> Result<(Sha256Digest, Reconciliation)> {
        let job =
            self.registry
                .enqueue_internal(self.project, nonce(1), JobKind::Index, nonce(key))?;
        let claimed = self
            .registry
            .claim_job_id(lease, job.id)?
            .context("the job cannot be claimed")?;
        assert_eq!(claimed.attempts, 1);
        let (_, receipt) = self.kernel.refresh_service_sources(RefreshRequest {
            refresh: Some(RefreshAttempt {
                job_id: job.id,
                attempt: 1,
            }),
            explicit: true,
            watch: None,
        })?;
        Ok((job.id, receipt.proof))
    }

    /// The next owner's recovery. Its read of the stored check fails if asked.
    fn recover(&mut self, lease: &ProjectLease, readable: bool) -> Result<Option<Instant>> {
        let kernel = self.kernel.clone();
        recover_jobs(&self.runtime, &mut self.registry, lease, None, move || {
            ensure!(readable, "injected read failure");
            kernel.stored_reconciliation()
        })
    }
}

/// Once for a scan that changed the publication and once for one that found
/// nothing to change. The saved file changes meanwhile, so a second scan would
/// publish something else.
#[test]
fn a_committed_scan_is_settled_without_another_one_after_its_check_could_not_be_read() -> Result<()>
{
    let mut folder = Folder::new()?;
    let mut lease = folder.owner()?;
    let (first, published) = folder.commit(&lease, 2)?;
    folder.registry.complete_job(
        &lease,
        first,
        JobOutcome::Succeeded {
            revision: Some(published.publication),
        },
    )?;
    for (key, changes) in [(3, false), (4, true)] {
        let before = folder.kernel.stored_reconciliation()?.context("no check")?;
        if changes {
            std::fs::write(folder.root.join("a.txt"), "beta\n")?;
        }
        let (job, proof) = folder.commit(&lease, key)?;
        assert_eq!(proof.publication != before.publication, changes);
        drop(lease);
        std::fs::write(folder.root.join("a.txt"), format!("after {key}\n"))?;

        lease = folder.owner()?;
        assert!(folder.recover(&lease, false)?.is_some(), "a read is left");
        assert_eq!(folder.registry.job(job)?.state, JobState::Running);
        assert!(folder.registry.claim_job(&lease)?.is_none());

        assert_eq!(folder.recover(&lease, true)?, None);
        let settled = folder.registry.job(job)?;
        assert_eq!(settled.attempts, 1);
        assert_eq!(
            settled.outcome,
            Some(JobOutcome::Succeeded {
                revision: Some(proof.publication)
            })
        );
        assert!(folder.registry.claim_job(&lease)?.is_none());
        assert_eq!(folder.kernel.stored_reconciliation()?, Some(proof));
        std::fs::write(
            folder.root.join("a.txt"),
            if changes { "beta\n" } else { "alpha\n" },
        )?;
    }
    Ok(())
}

/// The stored check names this job's first attempt. Its second one was running.
#[test]
fn a_check_of_an_earlier_attempt_lets_the_job_run_again() -> Result<()> {
    let mut folder = Folder::new()?;
    let lease = folder.owner()?;
    let (job, proof) = folder.commit(&lease, 2)?;
    drop(lease);
    let lease = folder.owner()?;
    // The first takeover finds nothing, as if the commit had not happened.
    folder.registry.recover_jobs(&lease)?;
    let second = folder.registry.claim_job(&lease)?.context("claim")?;
    assert_eq!((second.id, second.attempts), (job, 2));
    drop(lease);
    let lease = folder.owner()?;
    assert_eq!(folder.kernel.stored_reconciliation()?, Some(proof));
    assert_eq!(folder.recover(&lease, true)?, None);
    assert_eq!(folder.registry.job(job)?.state, JobState::Pending);
    let third = folder.registry.claim_job(&lease)?.context("claim")?;
    assert_eq!((third.id, third.attempts), (job, 3));
    Ok(())
}

#[test]
fn a_stored_check_that_stays_unreadable_ends_the_job_with_the_reason() -> Result<()> {
    let mut folder = Folder::new()?;
    let lease = folder.owner()?;
    let (job, _) = folder.commit(&lease, 2)?;
    drop(lease);
    let lease = folder.owner()?;
    for _ in 0..2 {
        assert!(folder.recover(&lease, false)?.is_some());
        assert_eq!(folder.registry.job(job)?.state, JobState::Running);
    }
    assert_eq!(folder.recover(&lease, false)?, None);
    let job = folder.registry.job(job)?;
    assert_eq!(job.state, JobState::Failed);
    assert!(matches!(job.outcome, Some(JobOutcome::Failed { .. })));

    // The folder goes on. A later job can be claimed, and if its check cannot
    // be read either, it has both reads of its own.
    let (later, proof) = folder.commit(&lease, 3)?;
    drop(lease);
    let lease = folder.owner()?;
    for _ in 0..2 {
        assert!(folder.recover(&lease, false)?.is_some());
        assert_eq!(folder.registry.job(later)?.state, JobState::Running);
    }
    assert_eq!(folder.recover(&lease, true)?, None);
    let later = folder.registry.job(later)?;
    assert_eq!(later.attempts, 1);
    assert_eq!(
        later.outcome,
        Some(JobOutcome::Succeeded {
            revision: Some(proof.publication)
        })
    );
    Ok(())
}

/// The job is settled without its check here, so nothing proved that earlier
/// failed work is over.
#[test]
fn a_settled_scan_clears_its_own_failed_reads_and_no_other_failure() -> Result<()> {
    let mut folder = Folder::new()?;
    let (work, engine) = (
        format!("work:{}", folder.project),
        Sha256Digest::from_bytes([9; 32]),
    );
    let lease = folder.owner()?;
    let (job, _) = folder.commit(&lease, 2)?;
    folder.registry.recovery_failed(&work, engine, 1)?;
    drop(lease);
    let lease = folder.owner()?;
    // One of the folder's two tries is spent, so one read is left to repeat.
    assert!(folder.recover(&lease, false)?.is_some());
    assert_eq!(folder.recover(&lease, false)?, None);
    assert_eq!(folder.registry.job(job)?.state, JobState::Failed);
    assert_eq!(folder.registry.recovery_budget(&work, engine)?.failures, 1);

    folder.commit(&lease, 3)?;
    drop(lease);
    let lease = folder.owner()?;
    assert!(folder.recover(&lease, false)?.is_some());
    assert_eq!(folder.registry.recovery_budget(&work, engine)?.failures, 1);
    Ok(())
}

/// After a service start, a recorded folder's automatic check waits for the
/// folder's startup delay. The worker leaves the job pending without an
/// attempt or a failure, and the recovery check admits it again at the time
/// the wait names, not at the next periodic scan.
#[test]
fn a_startup_wait_leaves_the_job_pending_until_its_time() -> Result<()> {
    let mut folder = Folder::new()?;
    let lease = folder.owner()?;
    let (first, published) = folder.commit(&lease, 2)?;
    folder.registry.complete_job(
        &lease,
        first,
        JobOutcome::Succeeded {
            revision: Some(published.publication),
        },
    )?;
    let job =
        folder
            .registry
            .enqueue_internal(folder.project, nonce(1), JobKind::Index, nonce(3))?;
    let claimed = folder.registry.claim_job_id(&lease, job.id)?;
    assert_eq!(claimed.context("the job cannot be claimed")?.attempts, 1);
    // Far in the future, so that only this test releases the wait.
    let ready = 4_000_000_000_000;
    // As refresh_service_sources returns it, under its context.
    let waited = Err(anyhow::Error::new(airk_kernel::current::StartupWait {
        ready_unix_ms: ready,
    })
    .context("refresh the folder"));
    assert!(defer_startup_wait(
        &mut folder.registry,
        &lease,
        job.id,
        &waited
    )?);
    let pending = folder.registry.job(job.id)?;
    assert_eq!(pending.state, JobState::Pending);
    assert_eq!(pending.attempts, 0, "the wait took no attempt");
    assert!(pending.outcome.is_none());
    assert!(folder.registry.claim_job(&lease)?.is_none(), "it waits");
    assert!(folder.registry.waiting_recoveries(ready - 1)?.is_empty());
    assert_eq!(folder.registry.waiting_recoveries(ready)?.len(), 1);
    folder.registry.check_recovery(job.id, true, ready)?;
    let again = folder
        .registry
        .claim_job(&lease)?
        .context("the wait is over")?;
    assert_eq!((again.id, again.attempts), (job.id, 1));
    // Any other error is not a wait.
    assert!(!defer_startup_wait(
        &mut folder.registry,
        &lease,
        job.id,
        &Err(anyhow::anyhow!("waiting for indexing capacity"))
    )?);
    Ok(())
}

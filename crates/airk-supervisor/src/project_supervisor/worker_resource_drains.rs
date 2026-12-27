// SPDX-License-Identifier: Apache-2.0
//! Native resource ownership after a child exits; never an authorization ledger.
use super::{ChildWorker, Incarnation, WorkerIdentity};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

const MAX_DRAINING_WORKERS: usize = 128;

#[cfg(test)]
mod tests;

struct ResourceOwner {
    identity: WorkerIdentity,
    child_reaped: bool,
    released: bool,
}

#[derive(Default)]
pub(super) struct WorkerResourceDrains {
    owners: BTreeMap<Incarnation, ResourceOwner>,
    /// The projects whose last start gave no answer. An owner without an
    /// identity is no entry of `owners`, and one that answered the first step
    /// can still hang in the second, so neither can stand for this.
    unanswered: BTreeSet<airk_core::service::ProjectBinding>,
}

impl WorkerResourceDrains {
    /// How the last start of `project` ended. The next start replaces it.
    pub fn start_ended(&mut self, project: airk_core::service::ProjectBinding, unanswered: bool) {
        if unanswered {
            self.unanswered.insert(project);
        } else {
            self.unanswered.remove(&project);
        }
    }

    pub fn start_unanswered(&self, project: airk_core::service::ProjectBinding) -> bool {
        self.unanswered.contains(&project)
    }

    /// Reserve before losing the original ChildWorker. The caller then marks
    /// that child as exiting, preventing new jobs/grants/provider deliveries.
    /// Capacity errors leave the original owning child and charges intact.
    pub fn reserve(&mut self, worker: &ChildWorker) -> Result<WorkerIdentity> {
        let identity = worker
            .identity
            .context("native exit identity unavailable")?;
        self.reserve_identity(identity)?;
        Ok(identity)
    }

    pub fn reserve_identity(&mut self, identity: WorkerIdentity) -> Result<()> {
        if let Some(old) = self.owners.get(&identity.worker) {
            ensure!(old.identity == identity, "native exit owner changed");
            return Ok(());
        }
        ensure!(
            self.owners.len() < MAX_DRAINING_WORKERS,
            "native exit owner capacity exceeded"
        );
        self.owners.insert(
            identity.worker,
            ResourceOwner {
                identity,
                child_reaped: false,
                released: false,
            },
        );
        Ok(())
    }

    /// Only the existing native child owner calls this after Drop completed its
    /// actual process/descendant/reader drain. EOF and deadlines never call it.
    pub fn child_reaped(&mut self, identity: WorkerIdentity) -> Result<()> {
        self.owner_mut(identity)?.child_reaped = true;
        Ok(())
    }

    pub fn ready(&self, identity: WorkerIdentity) -> Result<bool> {
        Ok(self.owner(identity)?.child_reaped)
    }

    /// The caller releases the existing Resources/Broker charges exactly once,
    /// and marks this only after their canonical release succeeds.
    pub fn mark_released(&mut self, identity: WorkerIdentity) -> Result<()> {
        let owner = self.owner_mut(identity)?;
        ensure!(owner.child_reaped, "native exit resources are not complete");
        owner.released = true;
        Ok(())
    }

    pub fn released(&self, identity: WorkerIdentity) -> Result<bool> {
        Ok(self.owner(identity)?.released)
    }
    pub fn identities(&self) -> Vec<WorkerIdentity> {
        self.owners.values().map(|owner| owner.identity).collect()
    }
    pub fn is_empty(&self) -> bool {
        self.owners.is_empty()
    }
    pub fn contains(&self, identity: WorkerIdentity) -> bool {
        self.owners
            .get(&identity.worker)
            .is_some_and(|owner| owner.identity == identity)
    }
    pub fn for_project(&self, project: airk_core::service::ProjectBinding) -> Vec<WorkerIdentity> {
        self.owners
            .values()
            .filter(|owner| owner.identity.project == project)
            .map(|owner| owner.identity)
            .collect()
    }
    /// Invoke only in the gate's pure, synchronous unclaimed-owner removal
    /// callback.
    pub fn remove_completed(&mut self, identity: WorkerIdentity) -> Result<()> {
        let owner = self.owner(identity)?;
        ensure!(
            owner.released && owner.child_reaped,
            "native exit owner still charged"
        );
        self.owners.remove(&identity.worker);
        Ok(())
    }
    fn owner(&self, identity: WorkerIdentity) -> Result<&ResourceOwner> {
        let owner = self
            .owners
            .get(&identity.worker)
            .context("native exit owner unavailable")?;
        ensure!(owner.identity == identity, "foreign native exit owner");
        Ok(owner)
    }
    fn owner_mut(&mut self, identity: WorkerIdentity) -> Result<&mut ResourceOwner> {
        let owner = self
            .owners
            .get_mut(&identity.worker)
            .context("native exit owner unavailable")?;
        ensure!(owner.identity == identity, "foreign native exit owner");
        Ok(owner)
    }
}

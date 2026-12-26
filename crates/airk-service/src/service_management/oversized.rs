// SPDX-License-Identifier: Apache-2.0
//! A folder whose scan failed because it is over a size limit. Its worker
//! measured what to leave out, and the owner of the registry leaves it out here
//! (Decision 194). A change by the user wins, and accepted work goes first.
use super::{CatalogRuntime, Envelope, mailbox};
use airk_catalog_control::catalog_source_change_control::size_adjustment::{
    MeasurementObsolete, draft_for_oversized,
};
use airk_core::{
    catalog_source_change::SourceChangeBusy,
    identity::Incarnation,
    index_freshness::FailureCode,
    service::{JobKind, ProjectBinding, RequestKey},
    source_policy::OversizedIndex,
};
use airk_store::service::registry::ServiceRegistry;
use anyhow::{Context, Result};
use std::{
    collections::VecDeque,
    path::Path,
    sync::{
        Arc, Weak,
        atomic::{AtomicUsize, Ordering},
        mpsc::TrySendError,
    },
    time::{Duration, Instant},
};

/// How long an error that says nothing about accepted work may last. After that
/// the folder stays as it is, and its next failed scan measures again.
const GIVE_UP: Duration = Duration::from_secs(600);

pub(super) struct Reporter {
    pub sender: Weak<mailbox::Sender>,
    pub pending: Arc<AtomicUsize>,
}

impl airk_supervisor::project_supervisor::OversizedIndexReporter for Reporter {
    fn try_report(
        &self,
        project: ProjectBinding,
        measured: Box<OversizedIndex>,
    ) -> std::result::Result<(), Box<OversizedIndex>> {
        let Some(sender) = self.sender.upgrade() else {
            return Err(measured);
        };
        self.pending.fetch_add(1, Ordering::AcqRel);
        match sender.try_send(Envelope::Oversized(project, measured)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(envelope) | TrySendError::Disconnected(envelope)) => {
                self.pending.fetch_sub(1, Ordering::AcqRel);
                let Envelope::Oversized(_, measured) = envelope else {
                    unreachable!("the queue gives back what it was given");
                };
                Err(measured)
            }
        }
    }
}

/// The folders that an earlier service may have left as they were. A measurement
/// is kept in memory only, so it is lost when the service ends before the
/// adjustment. This looks at each folder once after the start.
pub(super) struct Unadjusted {
    folders: Option<VecDeque<ProjectBinding>>,
    give_up: Instant,
}

impl Unadjusted {
    pub fn new(now: Instant) -> Self {
        Self {
            folders: None,
            give_up: now + GIVE_UP,
        }
    }

    /// Look at the next folder. One whose last scan failed because it is over a
    /// size limit, and that AIRK has not adjusted since, is scanned again now.
    /// That scan fails too and measures the folder.
    pub fn advance(
        &mut self,
        registry: &mut ServiceRegistry,
        service: Incarnation,
        now: Instant,
    ) -> Result<()> {
        let folders = match &mut self.folders {
            Some(folders) => folders,
            None => self.folders.insert(registry.bindings()?.into()),
        };
        let Some(project) = folders.pop_front() else {
            return Ok(());
        };
        let looked = scan_again_if_due(registry, service, project);
        if looked.is_err() && now < self.give_up {
            // For example a busy registry. The others go first.
            folders.push_back(project);
        }
        looked
    }
}

fn scan_again_if_due(
    registry: &mut ServiceRegistry,
    service: Incarnation,
    project: ProjectBinding,
) -> Result<()> {
    if due(registry, project)? {
        let nonce = airk_kernel::service_broker::new_instance_id()?;
        registry.enqueue_internal(project, service, JobKind::Reconcile, nonce)?;
    }
    Ok(())
}

fn due(registry: &ServiceRegistry, project: ProjectBinding) -> Result<bool> {
    if !registry.is_registered(project)? {
        return Ok(false);
    }
    let now = registry.source_freshness(project, super::unix_ms_now()?, None)?;
    let failure = now.attempt.and_then(|attempt| attempt.failure);
    let over = failure == Some(FailureCode::SourceLimitExceeded);
    // The freshness of a watched folder is pending as long as its changes are not
    // indexed, also while no scan is due for hours. Only a scan that is accepted
    // already would measure the folder.
    if !over || now.paused || registry.has_unsettled_scan(project)? {
        return Ok(false);
    }
    let Some(index) = registry
        .catalog_index_for_binding(project)?
        .filter(|index| !index.tombstone)
    else {
        return Ok(false);
    };
    let policy = registry.catalog_policy_status(index.id)?;
    Ok(!policy.is_some_and(|policy| policy.size_adjustment_open))
}

pub(super) struct OversizedWork {
    pub project: ProjectBinding,
    pub measured: Box<OversizedIndex>,
    pub next_attempt: Instant,
    give_up: Instant,
}

/// What one attempt came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Attempt {
    LeftOut,
    /// The index is not the measured one any more, so nothing changes.
    Obsolete,
    /// Try again at this time.
    Wait(Instant),
    /// The error lasted too long.
    GivenUp,
}

impl OversizedWork {
    pub fn new(project: ProjectBinding, measured: Box<OversizedIndex>, now: Instant) -> Self {
        Self {
            project,
            measured,
            next_attempt: now,
            give_up: now + GIVE_UP,
        }
    }

    pub fn judge(&mut self, outcome: &Result<()>, now: Instant) -> Attempt {
        let Err(error) = outcome else {
            return Attempt::LeftOut;
        };
        if error.is::<MeasurementObsolete>() {
            return Attempt::Obsolete;
        }
        if error.is::<SourceChangeBusy>() {
            // The user's work can take as long as it needs.
            self.give_up = now + GIVE_UP;
        } else if now >= self.give_up {
            return Attempt::GivenUp;
        }
        self.next_attempt = now + Duration::from_secs(1);
        Attempt::Wait(self.next_attempt)
    }

    /// Review and apply the exclusions in one turn. Every attempt has its own
    /// key. Once the registry has accepted one, its continuation belongs to the
    /// catalog, also after a restart.
    pub fn advance(
        &self,
        registry: &mut ServiceRegistry,
        root: &Path,
        native: &mut CatalogRuntime,
    ) -> Result<()> {
        native.reconcile(registry)?;
        let state = registry.catalog_state()?.context("catalog unavailable")?;
        native.gate.begin_issue(state.namespace, state.revision)?;
        let (namespace, epoch) = registry.saved_request_epoch()?;
        let key = RequestKey {
            namespace,
            epoch,
            nonce: airk_kernel::service_broker::new_instance_id()?,
        };
        let now_ms = super::unix_ms_now()?;
        let draft = draft_for_oversized(registry, root, self.project, &self.measured, key, now_ms)?;
        #[cfg(test)]
        tests::before_apply(self.project);
        let applied =
            native
                .coordinator
                .apply_own_fenced(registry, &draft.request, draft.preview_digest);
        if let Err(error) = applied
            && registry
                .catalog_fence_observation(draft.request.caller, &draft.request.key)?
                .is_none()
        {
            return Err(error);
        }
        native.reconcile(registry)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

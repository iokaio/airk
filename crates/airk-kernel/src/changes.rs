// SPDX-License-Identifier: Apache-2.0
//! Collect the evidence for one folder's index freshness. The answer itself
//! comes only from `airk_core::index_freshness::derive`.
use crate::unix_ms;
use crate::{Kernel, current::runtime::revision};
use airk_core::{
    identity::{RevisionToken, Sha256Digest},
    index_freshness::{
        AttemptOutcome, FailureCode, FolderFreshness, FreshnessCoverage, FreshnessInput,
        Reconciliation, RefreshAttempt, RefreshReceipt, SourceAttempt, SourceObservation,
        WatchEvidence, derive,
    },
};
use airk_store::current::CurrentRead;
use anyhow::Result;

/// Where a test can act during the derivation of one answer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// Everything but the selected publication is known.
    Inputs,
    /// The active slot was read, its token was not.
    Slot,
}

#[cfg(not(test))]
fn reached(_: Look) {}

#[cfg(test)]
type Interruption = (Look, Box<dyn FnOnce()>);
#[cfg(test)]
thread_local! {
    static INTERRUPTION: std::cell::RefCell<Option<Interruption>> =
        const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn reached(at: Look) {
    let due = INTERRUPTION.with_borrow_mut(|next| next.take_if(|(look, _)| *look == at));
    if let Some((_, act)) = due {
        act();
    }
}

impl Kernel {
    /// Freshness of the folder's selected publication.
    pub fn index_freshness(&self) -> FolderFreshness {
        self.observe_freshness(None, None)
    }

    /// Freshness of the exact publication a read used, for its reply. A failure
    /// code and status-only job fields belong to `airk_status` and are not
    /// repeated with search, overview or map-change evidence (Decision 196).
    pub fn publication_freshness(&self, publication: RevisionToken) -> FolderFreshness {
        self.observe_freshness(Some(publication), None)
            .for_evidence_reply()
    }

    /// Freshness for a caller that waited for the refresh this receipt came
    /// from. While the folder still holds that proof and nothing is
    /// outstanding, it is a dated check even with watching off. Any later
    /// change, request or failed attempt that is known stays visible.
    ///
    /// Only the reply to a read that names that refresh may use this, and only
    /// within the minute after it ended, which the service checks. A status read uses [`Self::index_freshness`].
    pub fn freshness_after_refresh(&self, receipt: &RefreshReceipt) -> FolderFreshness {
        self.observe_freshness(None, Some(receipt))
    }

    /// Whether the service has told this worker how `job` ended, and what its
    /// watcher saw while it ran. The service sends a sample about once a
    /// second. Until then, a read right after the job is judged by a sample
    /// from before its end. This opens no reader.
    pub fn knows_refresh(&self, job: Sha256Digest) -> bool {
        let sample = self.source_observation().ok().flatten();
        sample.is_some_and(|(source, _)| {
            let ended = source
                .attempt
                .is_some_and(|attempt| attempt.job == Some(job));
            let watched = source.watch != WatchEvidence::Native
                || (source.reading).is_some_and(|reading| reading.closed == Some(job));
            ended && watched
        })
    }

    /// The check stored with the selected index, if one has completed.
    pub fn stored_reconciliation(&self) -> Result<Option<Reconciliation>> {
        let selected = self.refresh_service_snapshot()?;
        if selected.current_scope()?.is_none() || !selected.store.plain_index_present()? {
            return Ok(None);
        }
        selected.store.plain_read()?.reconciliation()
    }

    /// The same check, with the exclusions that its scan used. For the owner
    /// that settles the job of a worker that is gone.
    pub fn finished_scan(&self) -> Result<Option<airk_store::current::plain::FinishedScan>> {
        let selected = self.refresh_service_snapshot()?;
        if selected.current_scope()?.is_none() || !selected.store.plain_index_present()? {
            return Ok(None);
        }
        selected.store.plain_read()?.finished_scan()
    }

    /// The receipt of one successful refresh, for a caller that waited for it.
    /// `refresh` and `publication` come from the job's own record: its ID, its
    /// attempt number and the revision it succeeded with. `None` if the stored
    /// check is of any other attempt or publication.
    pub fn refresh_receipt(
        &self,
        refresh: RefreshAttempt,
        publication: RevisionToken,
    ) -> Result<Option<RefreshReceipt>> {
        Ok(self
            .stored_reconciliation()?
            .filter(|proof| proof.refresh == Some(refresh) && proof.publication == publication)
            .map(|proof| RefreshReceipt { proof }))
    }

    fn observe_freshness(
        &self,
        publication: Option<RevisionToken>,
        receipt: Option<&RefreshReceipt>,
    ) -> FolderFreshness {
        let read = (|| {
            let indexed = self.current_scope()?.is_some() && self.store.plain_index_present()?;
            indexed.then(|| self.current_reader()).transpose()
        })();
        match read {
            Ok(read) => self.read_freshness(read.as_deref(), publication, receipt),
            Err(_) => self.unavailable_freshness(None),
        }
    }

    /// Whether this caller may see the whole folder. A narrowed read by a
    /// caller who may is still answered for the folder.
    fn whole_folder(&self, read: Option<&CurrentRead>) -> bool {
        self.scoped_index_id().is_none()
            || read.is_some_and(|read| !read.selected_scope_restricts_paths())
            || (read.is_none() && self.expected_policy_full_scope())
    }

    pub(crate) fn unavailable_freshness(&self, read: Option<&CurrentRead>) -> FolderFreshness {
        let whole = self.whole_folder(read);
        let describes = if whole {
            FreshnessCoverage::Folder
        } else {
            FreshnessCoverage::Selection
        };
        let mut freshness =
            FolderFreshness::unavailable(self.scoped_index_id(), describes, unix_ms());
        if whole
            && let Ok(Some((source, true))) = self.source_observation()
            && let Some(active) = source.active
            && (!source.paused || !active.is_reconcile())
        {
            freshness.job = Some(active);
        }
        freshness
    }

    /// The same answer over a reader the caller already holds.
    pub(crate) fn read_freshness(
        &self,
        read: Option<&CurrentRead>,
        publication: Option<RevisionToken>,
        receipt: Option<&RefreshReceipt>,
    ) -> FolderFreshness {
        self.derived_freshness(read, publication, receipt)
            .unwrap_or_else(|_| self.unavailable_freshness(read))
    }

    fn derived_freshness(
        &self,
        read: Option<&CurrentRead>,
        publication: Option<RevisionToken>,
        receipt: Option<&RefreshReceipt>,
    ) -> Result<FolderFreshness> {
        let selected = read.map(|read| read.token().map(revision)).transpose()?;
        let roots =
            airk_store::roots::RootConfig::load(self.store.directory(), &self.root_id())?.roots;
        let (source, live) = match self.source_observation()? {
            Some((source, live)) => (Some(source), live),
            None => (None, false),
        };
        let publication = publication.or(selected);
        let mut input = FreshnessInput {
            index_id: self.scoped_index_id(),
            now_unix_ms: unix_ms(),
            publication,
            superseded: false,
            sources: Some(airk_store::current::collection::source_binding_identity(
                &roots,
                self.source_policy_digest()?,
            )),
            reconciliation: read.map(CurrentRead::reconciliation).transpose()?.flatten(),
            source,
            live,
            receipt: receipt.cloned(),
            changes: None,
            whole_folder: self.whole_folder(read),
        };
        reached(Look::Inputs);
        // Last, so that nothing above can vouch for a publication that another
        // one has replaced since the caller opened its reader.
        input.superseded = read.is_some() && self.selected_publication()? != publication;
        Ok(derive(&input))
    }

    /// The publication that a new request would read now, whatever reader this
    /// request already holds. `None` if a replacement was switched in during
    /// the look. A lock or a database that is busy is looked at again for a
    /// moment ([`Self::while_busy`]); a changed selection is an answer.
    fn selected_publication(&self) -> Result<Option<RevisionToken>> {
        let token = self.while_busy(|| match &self.service_collection {
            Some(collection) => collection.look_at_selected(|| reached(Look::Slot)),
            None => (self.store)
                .plain_token_nowait(&self.root_id(), &self.collection)
                .map(Some),
        })?;
        Ok(token.map(revision))
    }

    /// Service source work lives in the user's service registry, not in the
    /// local queue. Never substitute that unrelated queue for a service sample.
    /// The flag says whether the sample still speaks for now.
    fn source_observation(&self) -> Result<Option<(SourceObservation, bool)>> {
        if self.service_collection.is_some() {
            return Ok(self
                .service_freshness
                .as_ref()
                .and_then(|cache| cache.read(cache.now())));
        }
        let queued = airk_store::scheduler::Queue::new(&self.data_root)
            .status(&self.collection, &self.root_id())?;
        let mut source = SourceObservation {
            observed_unix_ms: unix_ms(),
            watch: WatchEvidence::Off,
            configuration_epoch: 0,
            reading: None,
            pending: false,
            paused: false,
            active: None,
            attempt: None,
        };
        if let Some(job) = queued {
            // The local queue records requests, not an unbroken watch, and its
            // work has no job identity to report as a refresh.
            source.watch = WatchEvidence::Polled;
            source.pending =
                job.running_revision != 0 || job.requested_revision > job.completed_revision;
            source.paused = job.paused;
            source.attempt =
                (job.error.is_some() || job.scan_error.is_some()).then_some(SourceAttempt {
                    job: None,
                    attempt: None,
                    outcome: AttemptOutcome::Failed,
                    publication: None,
                    failure: Some(FailureCode::RefreshFailed),
                });
        }
        Ok(Some((source, true)))
    }

    pub fn discovery_observation(
        &self,
        expected: airk_core::identity::RevisionToken,
    ) -> anyhow::Result<Option<airk_core::readiness::DiscoveryReadiness>> {
        if self.cached_restricted_metadata(expected)? {
            return Ok(None);
        }
        let read = self.current_reader()?;
        self.require_index_metadata(&read)?;
        if crate::current::runtime::revision(read.token()?) != expected {
            return Ok(None);
        }
        Ok(Some(crate::current::progress::readiness(
            &read,
            &self.store,
        )?))
    }

    pub fn readiness_observation(
        &self,
        expected: airk_core::identity::RevisionToken,
    ) -> anyhow::Result<Option<airk_core::readiness::DiscoveryReadiness>> {
        if self.cached_restricted_metadata(expected)? {
            return Ok(None);
        }
        let read = self.current_reader()?;
        self.require_index_metadata(&read)?;
        if crate::current::runtime::revision(read.token()?) != expected {
            return Ok(None);
        }
        Ok(Some(crate::current::progress::readiness(
            &read,
            &self.store,
        )?))
    }
}

#[cfg(test)]
mod tests;

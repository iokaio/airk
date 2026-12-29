// SPDX-License-Identifier: Apache-2.0
//! Scan preparation and publication for the single current index.
//!
//! The base pass writes into the plain index (`airk_store::index`): every
//! batch is one `CurrentUpdater` publication, one SQLite transaction. The scan
//! keeps each fresh extraction in memory with its batch; nothing is written
//! per file. A file whose stored record is unchanged needs no work.
use super::{
    CurrentUpdater, examination::examined_sources, progress, update::PlainOptions,
    update::PlainPayloads,
};
use crate::Kernel;
use airk_core::{
    Artifact,
    identity::{Incarnation, Sha256Digest},
    index_freshness::{
        ReconciledScan, Reconciliation, RefreshAttempt, RefreshReceipt, WatchOpening,
    },
};
use airk_store::{
    WriterLock,
    current::{
        ArtifactChange, CapturedInput, CurrentScope,
        collection::CollectionConfiguration,
        plain_writer::{CapturedPayload, PlainRead, PlainResource, PlainStage},
    },
    quota::Quota,
    service::collection::integrity::MAX_RECENT_PATHS,
};
use anyhow::{Context, Result, ensure};

const MAX_INDEX_RESERVATION_BYTES: u64 = 32 << 30;
const INITIAL_BATCH_FILES: usize = 32;
/// A pending batch is flushed before its captured source bytes pass this.
const MAX_BATCH_BYTES: usize = 64 << 20;

/// Who asked for a whole-folder scan, and what the service knew when it
/// dispatched it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RefreshRequest {
    /// The service job and attempt that run the scan.
    pub refresh: Option<RefreshAttempt>,
    /// Someone asked for this refresh. It then replaces an earlier complete
    /// index in one step, at its end, or not at all.
    pub explicit: bool,
    /// How the service watched the folder before the scan.
    pub watch: Option<WatchOpening>,
}

/// A source root named another directory after the scan than before it, so the
/// scan describes neither.
#[derive(Clone, Copy, Debug)]
pub struct SourceRootChanged;
impl std::fmt::Display for SourceRootChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a source root was replaced during indexing")
    }
}
impl std::error::Error for SourceRootChanged {}

/// What a refresh that did not finish left selected, as context of its error.
#[derive(Clone, Debug)]
pub struct RetainedCheck {
    pub publication: airk_core::identity::RevisionToken,
    /// The last completed check. It names the publication it covers.
    pub reconciliation: Option<Reconciliation>,
}
impl std::fmt::Display for RetainedCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the refresh did not finish; the previous index stays selected")
    }
}
impl std::error::Error for RetainedCheck {}

/// The points at which a refresh that publishes in one step can still stop.
/// Tests act on them; other builds do nothing here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The root directories are about to be identified, before or after the scan.
    Identifying,
    /// One batch is staged, and not visible.
    Staged,
    /// Every source has been read. The roots are not yet checked again.
    Scanned,
    /// The last batch has every body that it will write. None is staged.
    Publishing,
    /// Every batch is staged. Only the commit is left.
    Committing,
    /// The scan found nothing to publish and is about to record its check.
    Recording,
}
#[cfg(not(test))]
fn reach(_: Step) -> Result<()> {
    Ok(())
}
#[cfg(test)]
type StepObserver = Box<dyn FnMut(Step) -> Result<()>>;
#[cfg(test)]
thread_local! {
    static STEPS: std::cell::RefCell<Option<StepObserver>> =
        const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn reach(step: Step) -> Result<()> {
    STEPS.with(|observer| match observer.borrow_mut().as_mut() {
        Some(observe) => observe(step),
        None => Ok(()),
    })
}
/// Run `work` while this thread reports each step it reaches to `observe`.
#[cfg(test)]
pub(crate) fn observing_steps<T>(
    observe: impl FnMut(Step) -> Result<()> + 'static,
    work: impl FnOnce() -> T,
) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            STEPS.with(|observer| *observer.borrow_mut() = None);
        }
    }
    STEPS.with(|observer| *observer.borrow_mut() = Some(Box::new(observe)));
    let _reset = Reset;
    work()
}

/// The source of file values and clocks for a check: the running system's,
/// or in tests one installed for this thread.
type SharedValues = std::rc::Rc<std::cell::RefCell<dyn airk_ingest::file_checks::ValueSource>>;
#[cfg(not(any(test, feature = "test-support")))]
fn injected_values() -> Option<SharedValues> {
    None
}
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static VALUES: std::cell::RefCell<Option<SharedValues>> =
        const { std::cell::RefCell::new(None) };
}
#[cfg(any(test, feature = "test-support"))]
fn injected_values() -> Option<SharedValues> {
    VALUES.with(|values| values.borrow().clone())
}
/// Run `work` while every check on this thread takes its file values and its
/// clocks from `values`.
#[cfg(any(test, feature = "test-support"))]
pub fn with_file_values<T>(values: SharedValues, work: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            VALUES.with(|values| *values.borrow_mut() = None);
        }
    }
    VALUES.with(|slot| *slot.borrow_mut() = Some(values));
    let _reset = Reset;
    work()
}

/// The start of a check: one reading of the wall clock and the monotonic
/// clock, in nanoseconds, from the values the scan then uses. The kernel's
/// continuity check ends at this reading and the scan's own starts at it.
fn check_clock(values: &mut dyn airk_ingest::file_checks::ValueSource) -> (i64, i64) {
    (values.now_unix_ns(), values.elapsed_ns())
}

/// A clock reading in milliseconds; one before the epoch counts as 0.
fn millis(ns: i64) -> u64 {
    u64::try_from(ns / 1_000_000).unwrap_or(0)
}

#[cfg(test)]
mod file_check_tests;

fn incarnation() -> Result<Incarnation> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("allocate current identity: {e}"))?;
    Ok(Incarnation::from_bytes(bytes))
}

// Spend up to four times the previous publication duration preparing the next
// batch, within a 2-30 second scan interval. Count/byte caps can publish sooner;
// this is not a wall-clock publication deadline.
fn publication_interval(elapsed: std::time::Duration) -> std::time::Duration {
    elapsed.saturating_mul(4).clamp(
        std::time::Duration::from_secs(2),
        std::time::Duration::from_secs(30),
    )
}

fn same_artifact(old: &Artifact, new: &Artifact) -> Result<bool> {
    if old.retained.is_some()
        && new.retained.is_some()
        && old.chunks.is_empty()
        && new.chunks.is_empty()
        && old.facts.is_empty()
        && new.facts.is_empty()
    {
        return Ok(old.path == new.path
            && old.content_hash == new.content_hash
            && old.bytes == new.bytes
            && old.language == new.language
            && old.extraction_method == new.extraction_method
            && old.parse_status == new.parse_status
            && old.retained == new.retained);
    }
    Ok(serde_json::to_vec(old)? == serde_json::to_vec(new)?)
}

/// What only the last batch of a scan carries.
#[derive(Default)]
struct FinalBatch<'a> {
    moves: Option<&'a std::collections::BTreeMap<String, String>>,
    recount: bool,
    reconciled: Option<ReconciledScan>,
    observed: Option<&'a airk_store::current::file_checks::ObservedFiles>,
}

/// The changed files of the scan, published in bounded batches as they come.
struct ProgressiveBase<'a> {
    kernel: &'a Kernel,
    quota: &'a Quota,
    writer: &'a WriterLock,
    scope: &'a CurrentScope,
    configuration: &'a CollectionConfiguration,
    previous: &'a airk_core::Snapshot,
    /// Previous files plus every file published or batched by this scan.
    snapshot: airk_core::Snapshot,
    scan_work: progress::ScanWork,
    batch: std::collections::BTreeMap<String, ArtifactChange>,
    payloads: PlainPayloads,
    batch_bytes: usize,
    /// Publish every observed file (a full rebuild or a configuration change).
    force_all: bool,
    /// Path-scoped scans publish once at the end.
    intermediate: bool,
    /// Nothing becomes visible before the final batch.
    atomic: bool,
    /// The open publication of an atomic scan, from its first batch on.
    stage: Option<PlainStage>,
    staged_changes: u64,
    /// The first staged paths, up to the number that the audit queue keeps.
    staged_paths: std::collections::BTreeSet<String>,
    /// Scheduled scans publish their start and failure as discovery coverage.
    record_progress: bool,
    /// The publication this scan started from has a complete inventory.
    complete_before: bool,
    last_flush: std::time::Instant,
    flush_interval: std::time::Duration,
    last_pause_check: std::time::Instant,
    next_batch: usize,
    processed: u64,
    committed: u64,
    published_any: bool,
    current: airk_ingest::CurrentIndexWork,
    maintenance_error: Option<String>,
    first_ready_us: Option<u64>,
    started: std::time::Instant,
    /// Written with every batch when the scan started from files of this
    /// build's extractor: it names that extractor as their producer.
    produced: Option<airk_store::current::file_checks::ObservedFiles>,
}

impl ProgressiveBase<'_> {
    fn check_pause(&mut self) -> Result<()> {
        crate::service_execution::checkpoint()?;
        if crate::service_execution::installed() {
            return Ok(());
        }
        self.last_pause_check = std::time::Instant::now();
        if airk_store::scheduler::Queue::new(&self.kernel.data_root)
            .status(&self.kernel.collection, &self.kernel.root_id())?
            .is_some_and(|job| job.paused && !job.manual)
        {
            return Err(crate::scheduler::ScanPaused.into());
        }
        Ok(())
    }

    fn observe(&mut self, artifact: &Artifact, captured: Option<CapturedPayload>) -> Result<()> {
        crate::service_execution::source_bytes(artifact.bytes as u64)?;
        if self.last_pause_check.elapsed() >= std::time::Duration::from_secs(2) {
            self.check_pause()?;
        }
        self.processed += 1;
        if self.intermediate
            && !self.batch.is_empty()
            && self.last_flush.elapsed() >= self.flush_interval
        {
            self.flush()?;
        }
        let same = !self.force_all
            && self
                .previous
                .artifacts
                .get(&artifact.path)
                .map(|old| same_artifact(old, artifact))
                .transpose()?
                .unwrap_or(false);
        if same {
            self.committed += 1;
            return Ok(());
        }
        // A large captured input must not make a pending publication grow
        // without bound. Charge its logical source size conservatively.
        if self.intermediate
            && !self.batch.is_empty()
            && self.batch_bytes.saturating_add(artifact.bytes) > MAX_BATCH_BYTES
        {
            self.flush()?;
        }
        self.snapshot
            .artifacts
            .insert(artifact.path.clone(), artifact.clone());
        self.batch.insert(
            artifact.path.clone(),
            ArtifactChange::Upsert(Box::new(CapturedInput::new(artifact.clone()))),
        );
        match captured {
            Some(captured) => {
                self.payloads.insert(artifact.path.clone(), captured);
            }
            None => {
                self.payloads.remove(&artifact.path);
            }
        }
        self.batch_bytes = self.batch_bytes.saturating_add(artifact.bytes);
        if self.intermediate
            && (self.batch.len() >= self.next_batch || self.batch_bytes >= MAX_BATCH_BYTES)
        {
            self.flush()?;
        }
        Ok(())
    }

    fn resources(scan_work: &progress::ScanWork) -> Result<Vec<PlainResource>> {
        Ok(vec![
            scan_work.resource()?,
            PlainResource {
                key: "analysis".into(),
                body: None,
            },
        ])
    }

    fn publish(
        &mut self,
        changes: Vec<ArtifactChange>,
        resources: Vec<PlainResource>,
        options: FinalBatch<'_>,
    ) -> Result<super::CurrentUpdateResult> {
        let reservation = self
            .kernel
            .publication_reservation_with_limit(MAX_INDEX_RESERVATION_BYTES)?;
        let result = CurrentUpdater {
            store: &self.kernel.store,
            quota: self.quota,
            scope: self.scope,
            writer: self.writer,
            reservation: &reservation,
            configuration: Some(self.configuration),
        }
        .apply_scanned(
            &changes,
            resources,
            PlainOptions {
                payloads: std::mem::take(&mut self.payloads),
                moves: options.moves,
                recount: options.recount,
                reconciled: options.reconciled,
                observed: options.observed.or(self.produced.as_ref()),
                stage: self.stage.as_mut(),
            },
        )?;
        let upserted = changes.iter().filter_map(|change| match change {
            ArtifactChange::Upsert(input) => Some(input.artifact.path.as_str()),
            ArtifactChange::Delete(_) => None,
        });
        if self.stage.is_some() {
            self.staged_changes += changes.len() as u64;
            for path in upserted {
                if self.staged_paths.len() >= MAX_RECENT_PATHS {
                    break;
                }
                self.staged_paths.insert(path.to_owned());
            }
        } else {
            self.note_publication(result.commit.token, upserted);
        }
        self.published_any = true;
        if self.maintenance_error.is_none() {
            self.maintenance_error
                .clone_from(&result.commit.maintenance_error);
        }
        self.current.changed_artifacts = self
            .current
            .changed_artifacts
            .saturating_add(result.lexical.changed.changed_artifacts);
        self.current.lexical_documents = self
            .current
            .lexical_documents
            .saturating_add(result.lexical.changed.added_documents);
        Ok(result)
    }

    fn note_publication<'p>(
        &self,
        token: airk_store::current::CurrentToken,
        upserted: impl Iterator<Item = &'p str>,
    ) {
        if self.kernel.service_collection.is_some()
            && let Ok(mut audit) = self.kernel.lexical_audit.try_lock()
        {
            audit.note_publication(token, upserted);
        }
    }

    /// Make an atomic scan's publication visible. Nothing that follows may
    /// report the refresh as failed.
    fn commit_stage(&mut self) -> Result<()> {
        let Some(stage) = self.stage.take() else {
            return Ok(());
        };
        reach(Step::Committing)?;
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        crate::service_execution::refresh_test_rendezvous(b'b');
        self.check_pause()?;
        let token = stage.commit()?;
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        crate::service_execution::refresh_test_rendezvous(b'a');
        crate::service_execution::progress_committed(self.staged_changes);
        let paths = std::mem::take(&mut self.staged_paths);
        self.note_publication(token, paths.iter().map(String::as_str));
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        if self.batch.is_empty() {
            return Ok(());
        }
        if self.atomic && self.stage.is_none() {
            self.stage = Some(self.kernel.store.plain_stage(self.writer)?);
        }
        let _stage = airk_core::stage_timing::scope("index.flush");
        self.check_pause()?;
        let publication_started = std::time::Instant::now();
        let mut next_scan_work = self.scan_work.clone();
        next_scan_work.advanced(self.processed, self.committed + self.batch.len() as u64)?;
        let resources = Self::resources(&next_scan_work)?;
        let changes = std::mem::take(&mut self.batch)
            .into_values()
            .collect::<Vec<_>>();
        let count = changes.len() as u64;
        let result = self
            .publish(changes, resources, FinalBatch::default())
            .context("publish progressive base batch")?;
        self.committed += count;
        self.batch_bytes = 0;
        self.scan_work = next_scan_work;
        if self.stage.is_some() {
            reach(Step::Staged)?;
        } else {
            self.first_ready_us.get_or_insert_with(|| {
                u64::try_from(self.started.elapsed().as_micros()).unwrap_or(u64::MAX)
            });
            self.kernel
                .emit_progress(airk_core::readiness::IndexProgress {
                    collection: String::new(),
                    phase: "base_committed",
                    revision: Some(super::runtime::revision(result.commit.token).to_string()),
                    processed_artifacts: self.processed,
                    committed_artifacts: self.committed,
                    total_artifacts: None,
                    ..Default::default()
                });
        }
        // Amortize publications while keeping the initial batch small and
        // later batches bounded by count, bytes and scan time.
        self.flush_interval = publication_interval(publication_started.elapsed());
        self.next_batch = self.next_batch.saturating_mul(2).min(4096);
        self.last_flush = std::time::Instant::now();
        Ok(())
    }

    fn fail(&mut self, error: &anyhow::Error) -> Result<()> {
        // A direct index call reports its failure to the caller and leaves the
        // last publication as it was; a scheduled scan records it as coverage.
        // An atomic scan changes nothing, and its stage is dropped here.
        self.stage = None;
        if !self.intermediate || !self.record_progress || self.atomic {
            return Ok(());
        }
        // A refresh that stopped before its first batch changed nothing. The
        // complete publication it started from stays exactly as it was, and the
        // job outcome reports the failure.
        if self.complete_before && !self.published_any {
            return Ok(());
        }
        self.scan_work.advanced(self.processed, self.committed)?;
        self.scan_work.fail(error);
        let reservation = self.kernel.publication_reservation_with_limit(2 << 20)?;
        CurrentUpdater {
            store: &self.kernel.store,
            quota: self.quota,
            scope: self.scope,
            writer: self.writer,
            reservation: &reservation,
            configuration: None,
        }
        .apply_with_resources(&[], vec![self.scan_work.resource()?])?;
        Ok(())
    }
}

fn record_scan_failure(
    progressive: &mut ProgressiveBase<'_>,
    error: anyhow::Error,
) -> anyhow::Error {
    if let Err(recording) = progressive.fail(&error) {
        // Context preserves the original typed cause (especially ScanPaused).
        return error.context(format!(
            "could not publish scan failure status: {recording:#}"
        ));
    }
    error
}

impl Kernel {
    /// The old store's bootstrap recipe has no plain counterpart; a plain
    /// index is created in one step when the first scan starts.
    pub(crate) fn recover_runtime_bootstrap(&self) -> Result<()> {
        self.store.require_current_runtime_format()
    }

    fn current_configuration(
        &self,
        policy: &airk_ingest::adapters::profile::ExtractionPolicy,
    ) -> Result<CollectionConfiguration> {
        Ok(CollectionConfiguration {
            retained_profile: policy.retained_profile,
            source_policy_digest: self.source_policy_digest()?,
            generated_files_digest: self.generated_files_setting()?.digest()?,
            roots: self.configured_roots()?,
            extractor_version: airk_core::EXTRACTOR_VERSION.into(),
            extraction_policy_digest: crate::extraction::policy_digest(policy)?,
            index_detail: policy.legacy_detail(),
            vector_selection: Default::default(),
            model: None,
        })
    }

    fn discard_legacy_for_rebuild(&self, writer: &WriterLock) -> Result<()> {
        if self.store.plain_old_format()? {
            self.with_rebuild_source_policy(true, || {
                self.store
                    .discard_old_format_index(writer, &self.root_id(), &self.collection)
            })?;
        }
        Ok(())
    }

    pub(crate) fn initialize_current(&self) -> Result<crate::Status> {
        let writer = self.store.lock()?;
        self.discard_legacy_for_rebuild(&writer)?;
        if self.current_scope()?.is_some() && self.store.plain_index_present()? {
            drop(writer);
            return self.status();
        }
        let policy = self.rebuild_extraction_policy()?.policy;
        let configuration = self.current_configuration(&policy)?;
        self.bootstrap_current(&writer, &configuration)?;
        drop(writer);
        self.status()
    }

    /// The owner header and an empty plain index for this collection.
    fn bootstrap_current(
        &self,
        writer: &WriterLock,
        configuration: &CollectionConfiguration,
    ) -> Result<CurrentScope> {
        let scope = match self.current_scope()? {
            Some(scope) => scope,
            None => CurrentScope {
                root: self.root_id(),
                collection: self.collection.clone(),
                incarnation: self
                    .store
                    .service_incarnation()?
                    .map_or_else(incarnation, Ok)?,
            },
        };
        if !self.store.plain_index_present()? {
            self.store.plain_create(writer, &scope, configuration)?;
        }
        Ok(scope)
    }

    pub(crate) fn index_current(
        &self,
        full: bool,
        defer_completion: bool,
    ) -> Result<airk_ingest::IndexReport> {
        Ok(self
            .index_current_requested(full, defer_completion, RefreshRequest::default())?
            .0)
    }

    /// Scan the whole folder, and return the check that now covers it.
    pub(crate) fn index_current_requested(
        &self,
        full: bool,
        defer_completion: bool,
        request: RefreshRequest,
    ) -> Result<(airk_ingest::IndexReport, RefreshReceipt)> {
        let (report, receipt, _) =
            self.index_current_requested_with_in_use(full, defer_completion, request)?;
        Ok((report, receipt))
    }

    pub(crate) fn index_current_requested_with_in_use(
        &self,
        full: bool,
        defer_completion: bool,
        request: RefreshRequest,
    ) -> Result<(
        airk_ingest::IndexReport,
        RefreshReceipt,
        std::collections::BTreeSet<String>,
    )> {
        let (report, proof, held_paths) =
            self.index_current_once_with_in_use(full, defer_completion, None, request)?;
        let proof = proof.context("a whole-folder scan ended without its check")?;
        Ok((report, RefreshReceipt { proof }, held_paths))
    }

    /// Add what is still selected to the error of a refresh that did not
    /// finish. An index that cannot be read has nothing to add.
    pub(crate) fn with_retained_check(&self, error: anyhow::Error) -> anyhow::Error {
        let retained = (|| {
            let selected = self.refresh_service_snapshot()?;
            let read = selected.store.plain_read()?;
            anyhow::Ok(RetainedCheck {
                publication: super::runtime::revision(read.token()),
                reconciliation: read.reconciliation().ok().flatten(),
            })
        })();
        match retained {
            Ok(retained) => error.context(retained),
            Err(_) => error,
        }
    }

    /// Refresh saved logical paths; untouched bindings retain their indexed revision.
    pub fn index_paths(&self, paths: &[String]) -> Result<airk_ingest::IndexReport> {
        self.index_current_paths(paths, true)
    }

    pub(crate) fn index_current_paths(
        &self,
        paths: &[String],
        defer_completion: bool,
    ) -> Result<airk_ingest::IndexReport> {
        ensure!(
            !paths.is_empty()
                && paths.len() <= 1024
                && paths.iter().map(String::len).sum::<usize>() <= 1 << 20,
            "path hints exceed admission limits"
        );
        let paths = paths
            .iter()
            .map(|path| {
                let path = path.replace('\\', "/");
                airk_ingest::adapters::profile::validate_relative_path(&path)?;
                Ok(path)
            })
            .collect::<Result<std::collections::BTreeSet<_>>>()?;
        Ok(self
            .index_current_once(
                false,
                defer_completion,
                Some(&paths),
                RefreshRequest::default(),
            )?
            .0)
    }

    /// Discard an old-format collection (the old current store and no plain
    /// index) before model setup. A plain index is unchanged: a full scan
    /// re-extracts and replaces every file in it.
    pub fn prepare_full_rebuild(&self) -> Result<bool> {
        self.source_policy_for_work()?;
        let writer = self.store.lock()?;
        let obsolete = self.store.obsolete_rebuild_pending(&writer)?;
        self.with_rebuild_source_policy(obsolete, || {
            self.store.rebuild_obsolete_index(
                &writer,
                &self.collection_quota()?,
                &self.root_id(),
                &self.collection,
            )
        })
    }

    /// What the selected index holds. It is empty if there is no index, and if
    /// this build cannot read it.
    pub(crate) fn stored_scan_projection(&self) -> Result<airk_core::Snapshot> {
        let stored = || -> Result<Option<airk_core::Snapshot>> {
            if self.current_scope()?.is_none() || !self.store.plain_index_present()? {
                return Ok(None);
            }
            self.plain_scan_projection(&self.store.plain_read()?)
                .map(Some)
        };
        match stored() {
            Ok(stored) => Ok(stored.unwrap_or_else(|| self.empty_snapshot())),
            Err(error)
                if error.is::<airk_store::index::IncompatibleIndex>()
                    || airk_store::index::is_corrupt_index_error(&error) =>
            {
                Ok(self.empty_snapshot())
            }
            Err(error) => Err(error),
        }
    }

    /// The compact scan projection of the plain index: every stored record.
    fn plain_scan_projection(&self, read: &PlainRead) -> Result<airk_core::Snapshot> {
        let mut snapshot = self.empty_snapshot();
        snapshot.generation = read.sequence();
        snapshot.storage_format = 120;
        if let Some(state) = read.collection_state()? {
            snapshot.roots = state.configuration.roots;
            snapshot.extractor_version = state.configuration.extractor_version;
            snapshot.embedding_model = state
                .configuration
                .model
                .map(|m| m.pipeline_digest.to_string());
        }
        snapshot.artifacts = read.artifacts()?;
        ensure!(
            snapshot.artifacts.len() <= 100_000,
            "current inventory admission exceeded"
        );
        if let Some(bytes) = read.resource("analysis")? {
            let analysis: airk_store::current::analysis::AnalysisEvidence =
                serde_json::from_slice(&bytes)?;
            snapshot.analysis = Some(analysis.manifest);
            snapshot.imported_facts = analysis.facts;
            snapshot.imported_relationships = analysis.relationships;
        }
        Ok(snapshot)
    }

    /// Resources that describe the whole finished scan. They commit in the
    /// final batch's transaction, with its reconciliation record. An imported
    /// analysis stays while `examinations` are all that changed.
    fn final_resources(
        scan_work: Option<&progress::ScanWork>,
        keep_analysis: bool,
        examinations: std::collections::BTreeMap<String, Option<Vec<u8>>>,
    ) -> Result<Vec<PlainResource>> {
        let mut resources = Vec::new();
        if !keep_analysis {
            resources.push(PlainResource {
                key: "analysis".into(),
                body: None,
            });
        }
        if let Some(work) = scan_work {
            resources.push(work.resource()?);
        }
        resources.extend(
            examinations
                .into_iter()
                .map(|(key, body)| PlainResource { key, body }),
        );
        Ok(resources)
    }

    /// After the service started, an automatic whole-folder check of a folder
    /// with a stored record waits for the folder's own startup delay, so that
    /// folders do not all read every file at once. An explicit refresh, a
    /// rebuild, a path-scoped check and a first index never wait. A record that
    /// cannot be read makes no wait; the check then reports its own error.
    fn startup_wait(
        &self,
        full: bool,
        paths: Option<&std::collections::BTreeSet<String>>,
        request: &RefreshRequest,
        start: (u64, u64),
    ) -> Result<()> {
        use super::file_checks::{Schedule, last_start, startup_wait};
        use crate::execution::StartupWait;
        if !self.is_service_collection() || request.explicit || full || paths.is_some() {
            return Ok(());
        }
        let schedule = Schedule::of(&self.collection);
        let last = last_start(self.store.directory());
        if last.is_some() || start.1 >= schedule.startup_ms {
            return Ok(());
        }
        let checks = self
            .store
            .plain_index_present()
            .ok()
            .filter(|present| *present)
            .and_then(|_| self.store.plain_read().ok())
            .and_then(|read| read.stored_files().ok())
            .and_then(|stored| stored.checks);
        if startup_wait(checks.as_ref(), last, start.1, schedule) {
            return Err(StartupWait {
                ready_unix_ms: start.0.saturating_add(schedule.startup_ms - start.1),
            }
            .into());
        }
        Ok(())
    }

    fn index_current_once(
        &self,
        full: bool,
        defer_completion: bool,
        paths: Option<&std::collections::BTreeSet<String>>,
        request: RefreshRequest,
    ) -> Result<(airk_ingest::IndexReport, Option<Reconciliation>)> {
        let (report, proof, _) =
            self.index_current_once_with_in_use(full, defer_completion, paths, request)?;
        Ok((report, proof))
    }

    fn index_current_once_with_in_use(
        &self,
        full: bool,
        defer_completion: bool,
        paths: Option<&std::collections::BTreeSet<String>>,
        request: RefreshRequest,
    ) -> Result<(
        airk_ingest::IndexReport,
        Option<Reconciliation>,
        std::collections::BTreeSet<String>,
    )> {
        use crate::diagnostics::IndexFailureStage as Stage;
        self.source_policy_for_work()?;
        if self.is_service_collection() {
            self.store.require_current_runtime_format()?;
        }
        self.require_service_sources()
            .context(Stage("source_access"))?;
        let injected_values = injected_values();
        // The monotonic clock counts from this process's origin, so that the
        // start can be compared with the last check's.
        let mut native_values =
            airk_ingest::file_checks::NativeValues::since(super::file_checks::origin());
        let start_ns = match injected_values.as_ref() {
            Some(values) => check_clock(&mut *values.borrow_mut()),
            None => check_clock(&mut native_values),
        };
        let check_start = (millis(start_ns.0), millis(start_ns.1));
        self.startup_wait(full, paths, &request, check_start)?;
        let execution_lease =
            crate::execution::acquire(&self.data_root).context(Stage("execution_admission"))?;
        if full {
            self.prepare_full_rebuild()
                .context(Stage("rebuild_admission"))?;
        }
        let index_started = std::time::Instant::now();
        self.emit_progress(airk_core::readiness::IndexProgress {
            collection: String::new(),
            phase: "scan_started",
            ..Default::default()
        });
        let mut execution = if self.service_collection.is_some() {
            crate::limits::execution_from_grant(&execution_lease.plan)
                .context(Stage("extraction_admission"))?
        } else {
            crate::limits::configured_extraction_execution()
                .context(Stage("extraction_admission"))?
        };
        execution.requested = execution_lease.plan.requested_extraction_workers;
        execution.execution.workers = execution_lease.plan.extraction_workers;
        execution.execution.max_in_flight_source_bytes = execution.execution.workers
            * airk_ingest::ExtractionExecution::MAX_PARALLEL_SOURCE_BYTES;
        execution
            .execution
            .validate()
            .context(Stage("extraction_admission"))?;
        let writer = self.store.lock().context(Stage("writer_admission"))?;
        self.discard_legacy_for_rebuild(&writer)
            .context(Stage("rebuild_admission"))?;
        let quota = self.collection_quota().context(Stage("quota_open"))?;
        ensure!(
            !self.root.starts_with(quota.root()),
            "index storage must not contain sources"
        );
        let existing = self.current_scope().context(Stage("current_scope"))?;
        let read = if existing.is_some() && self.store.plain_index_present()? {
            Some(self.store.plain_read().context(Stage("read_snapshot"))?)
        } else {
            None
        };
        if let (Some(read), Some(scope)) = (&read, &existing) {
            ensure!(
                read.scope() == scope,
                "plain index belongs to another owner"
            );
        }
        let load_stage = airk_core::stage_timing::scope("index.load_previous");
        let mut previous = read
            .as_ref()
            .map(|read| self.plain_scan_projection(read))
            .transpose()
            .context(Stage("read_snapshot"))?
            .unwrap_or_else(|| self.empty_snapshot());
        drop(load_stage);
        let configured = self
            .rebuild_extraction_policy()
            .context(Stage("extraction_settings"))?;
        let policy = configured.policy;
        let roots = self.configured_roots().context(Stage("source_settings"))?;
        let capture_free = self
            .reservation_headroom(&quota)
            .context(Stage("quota_inventory"))?;
        // Held until the scan ends, so that its captures and batches share what
        // the collection may still use.
        let _capture = quota
            .reserve_available(
                &self.collection,
                (capture_free / 2).min(MAX_INDEX_RESERVATION_BYTES),
            )
            .context(Stage("capture_reservation"))?;
        let configuration = self.current_configuration(&policy)?;
        let catalog_sources = self.catalog_sources();
        let (applied, prior_scan_work) = match &read {
            Some(read) => (
                read.collection_state()
                    .context(Stage("read_configuration"))?,
                progress::read_plain_work(read).context(Stage("read_scan_work"))?,
            ),
            None => (None, None),
        };
        // A damaged record is still a check that an explicit refresh replaces.
        let checked_before = read
            .as_ref()
            .is_some_and(|read| !matches!(read.reconciliation(), Ok(None)));
        let stored_examinations = read
            .as_ref()
            .map(PlainRead::stored_examinations)
            .transpose()
            .context(Stage("read_snapshot"))?
            .unwrap_or_default();
        // What lets an automatic check leave unchanged files unopened. Values
        // that cannot be read are no values: every file is then opened.
        let stored_files = match &read {
            Some(read) if self.is_service_collection() => read.stored_files().unwrap_or_default(),
            _ => Default::default(),
        };
        // Stored output is reused for unchanged bytes only if this build's
        // extractor produced every stored file. A scan that starts so keeps
        // saying so with each batch; any other says so only once complete,
        // so an interrupted scan under a new extractor reuses nothing.
        let qualified = previous.artifacts.is_empty()
            || read
                .as_ref()
                .is_some_and(|read| read.produced_here().unwrap_or(false));
        drop(read);
        let configuration_changed = applied
            .as_ref()
            .map(|s| serde_json::to_vec(&s.configuration))
            .transpose()?
            != Some(serde_json::to_vec(&configuration)?);
        let permanent_policy = self.source_policy_for_work()?;
        let source_rules = self
            .source_rules(permanent_policy.as_deref())
            .context(Stage("source_settings"))?;
        if full {
            previous.extractor_version.clear();
        }
        // A hint cannot establish a new inventory or apply global policy changes.
        // Directory and ignore/configuration hints conservatively reconcile all paths.
        let paths = paths.filter(|paths| {
            existing.is_some()
                && !configuration_changed
                // One new file can make a whole folder a generated one.
                && !source_rules.setting().is_on()
                && previous.extractor_version == airk_core::EXTRACTOR_VERSION
                && prior_scan_work.as_ref().is_none_or(|work| work.complete())
                && !paths.iter().any(|path| {
                    let name = path.rsplit('/').next().unwrap_or(path);
                    matches!(
                        name,
                        ".gitignore" | ".airkignore" | ".gitmodules" | "compile_commands.json"
                    ) || policy
                        .declared_configurations()
                        .iter()
                        .any(|configuration| configuration == path)
                        || previous.artifacts.keys().any(|old| {
                            old.strip_prefix(path)
                                .is_some_and(|tail| tail.starts_with('/'))
                        })
                        || airk_store::roots::source_location(&previous.root, &previous.roots, path)
                            .and_then(|location| {
                                Ok(std::fs::symlink_metadata(
                                    std::path::Path::new(&location.root)
                                        .join(&location.relative_path),
                                )?
                                .is_dir())
                            })
                            .unwrap_or(false)
                })
        });
        // Only an automatic whole-folder check of an unchanged configuration
        // may leave files unopened, and not when its daily full read is due or
        // the clock cannot be shown to have run on since the last check.
        let daily = super::file_checks::daily(
            check_start.0,
            stored_files.checks.as_ref(),
            super::file_checks::Schedule::of(&self.collection),
        );
        let continuous = super::file_checks::continuous(
            stored_files.checks.as_ref(),
            super::file_checks::last_start(self.store.directory()),
            check_start,
        );
        let skipping = self.is_service_collection()
            && !request.explicit
            && !full
            && paths.is_none()
            && !configuration_changed
            && !daily.read_all
            && continuous
            && qualified
            && stored_files.checks.is_some();
        let (stored_entries, stored_refused) = if skipping {
            super::file_checks::scan_values(&stored_files)
        } else if stored_files.checks.is_some() {
            (
                Default::default(),
                super::file_checks::scan_refusals(&stored_files),
            )
        } else {
            Default::default()
        };
        let mut injected_guard = injected_values.as_ref().map(|values| values.borrow_mut());
        let values: &mut dyn airk_ingest::file_checks::ValueSource =
            match injected_guard.as_deref_mut() {
                Some(values) => values,
                None => &mut native_values,
            };
        let file_checks = if self.is_service_collection() {
            Some(airk_ingest::file_checks::FileChecks {
                values,
                environment: airk_ingest::file_checks::Environment::native(),
                limits: Default::default(),
                start: Some(start_ns),
                stored: stored_files.checks.filter(|_| skipping).map(|checks| {
                    airk_ingest::file_checks::Stored {
                        inputs: checks.inputs,
                        entries: &stored_entries,
                        refused: &stored_refused,
                    }
                }),
                held_refusals: stored_files.checks.map(|checks| {
                    airk_ingest::file_checks::StoredRefusals {
                        inputs: checks.inputs,
                        refused: &stored_refused,
                    }
                }),
            })
        } else {
            None
        };
        let scope = self
            .bootstrap_current(&writer, &configuration)
            .context("bootstrap current")?;
        // Every unscoped scan publishes in bounded batches. A full rebuild and a
        // configuration change replace every file batch by batch and recount at
        // the end. Only an explicit refresh of a folder that was complete once
        // keeps its batches invisible until the last.
        let intermediate = paths.is_none();
        let complete_before = existing.is_some()
            && applied.is_some()
            && prior_scan_work.as_ref().is_none_or(|work| work.complete());
        let atomic = intermediate
            && request.explicit
            && (checked_before || (complete_before && !previous.artifacts.is_empty()));
        // Another setting for generated files changes which files are in the
        // index, and nothing about a file that stays.
        let mut before = applied.as_ref().map(|state| state.configuration.clone());
        if let Some(before) = &mut before {
            before.generated_files_digest = configuration.generated_files_digest;
        }
        let force_all = full
            || match &before {
                Some(before) => serde_json::to_vec(before)? != serde_json::to_vec(&configuration)?,
                None => false,
            };
        let publish_scan_start = intermediate
            && !atomic
            && defer_completion
            && previous.artifacts.is_empty()
            && prior_scan_work.as_ref().is_none_or(|work| !work.complete());
        let mut scan_work = progress::ScanWork::start()?;
        if !intermediate && let Some(prior) = &prior_scan_work {
            scan_work = prior.clone();
        }
        let mut progressive = ProgressiveBase {
            kernel: self,
            quota: &quota,
            writer: &writer,
            scope: &scope,
            configuration: &configuration,
            previous: &previous,
            snapshot: previous.clone(),
            scan_work,
            batch: Default::default(),
            payloads: Default::default(),
            batch_bytes: 0,
            force_all,
            intermediate,
            atomic,
            stage: None,
            staged_changes: 0,
            staged_paths: Default::default(),
            record_progress: defer_completion,
            complete_before,
            last_flush: std::time::Instant::now(),
            flush_interval: std::time::Duration::from_secs(2),
            last_pause_check: std::time::Instant::now(),
            next_batch: INITIAL_BATCH_FILES,
            processed: 0,
            committed: 0,
            published_any: false,
            current: Default::default(),
            maintenance_error: None,
            first_ready_us: None,
            started: index_started,
            produced: qualified.then(|| airk_store::current::file_checks::ObservedFiles {
                produced: true,
                ..Default::default()
            }),
        };
        if publish_scan_start {
            let resources = vec![progressive.scan_work.resource()?];
            progressive
                .publish(vec![], resources, FinalBatch::default())
                .context("publish progressive scan start")?;
        }
        let mut reusable = std::collections::BTreeMap::new();
        for artifact in previous.artifacts.values() {
            if artifact
                .retained
                .as_ref()
                .is_some_and(|r| r.older_extractor)
            {
                continue;
            }
            let profile = artifact
                .retained
                .as_ref()
                .and_then(|r| r.profile.as_ref())
                .context("prior extraction profile missing")
                .context(Stage("prepare_reuse"))?;
            reusable
                .entry((
                    artifact.content_hash.clone(),
                    artifact.bytes,
                    profile.identity()?,
                ))
                .or_insert(artifact);
        }
        // Read before the first directory entry, and again after the last one. A
        // refresh that someone asked for needs both readings. An automatic scan
        // goes on without them, and its record then supports no `current`.
        let opening_roots = match self.scanned_roots(&roots, request.explicit) {
            Ok(roots) => roots,
            Err(error) => {
                return Err(
                    record_scan_failure(&mut progressive, error).context(Stage("scan_sources"))
                );
            }
        };
        let scan_started_unix_ms = crate::unix_ms();
        let scan_started = std::time::Instant::now();
        let scan_result = airk_ingest::with_discovery_progress(
            |count| {
                crate::service_execution::progress_phase(
                    airk_core::service_progress::WorkPhase::Discovering,
                );
                crate::service_execution::progress_discovered(count);
            },
            || {
                airk_ingest::scan_payloads_with_optional_control_snapshot(
                    &self.root,
                    &self.data_root,
                    &previous,
                    &roots,
                    self.scan_limits().context(Stage("scan_settings"))?,
                    &policy,
                    full,
                    execution.execution,
                    paths,
                    source_rules,
                    None,
                    file_checks,
                    |request| {
                        if !qualified {
                            return Ok(None);
                        }
                        let same = previous
                            .artifacts
                            .get(request.path)
                            .filter(|old| {
                                !old.retained.as_ref().is_some_and(|r| r.older_extractor)
                                    && old.content_hash == request.source_hash.to_string()
                                    && old.bytes == request.source_bytes
                                    && old.retained.as_ref().and_then(|r| r.profile.as_ref())
                                        == Some(request.profile)
                            })
                            .filter(|old| {
                                airk_store::roots::source_location(
                                    &previous.root,
                                    &previous.roots,
                                    &old.path,
                                )
                                .is_ok_and(|l| l.root == request.canonical_root)
                            });
                        let Some(old) = same.or_else(|| {
                            reusable
                                .get(&(
                                    request.source_hash.to_string(),
                                    request.source_bytes,
                                    request.profile.identity().ok()?,
                                ))
                                .copied()
                        }) else {
                            return Ok(None);
                        };
                        // A stored record's payload row exists by construction: the
                        // index keeps every payload a file references.
                        let mut artifact = old.clone();
                        artifact.path = request.path.to_owned();
                        Ok(Some(airk_ingest::observations::VerifiedReuse {
                            artifact,
                            basis: if same.is_some() {
                                airk_ingest::observations::ReuseBasis::SamePath
                            } else {
                                airk_ingest::observations::ReuseBasis::PriorContent
                            },
                        }))
                    },
                    |profile, artifact, _bytes, payload| {
                        crate::service_execution::progress_capture();
                        if payload.is_some() {
                            crate::service_execution::progress_extracted();
                        }
                        crate::service_execution::progress_phase(
                            airk_core::service_progress::WorkPhase::Extracting,
                        );
                        let (compact, captured) = if artifact
                            .retained
                            .as_ref()
                            .is_some_and(|r| r.profile.as_ref() == Some(profile))
                        {
                            (artifact.clone(), None)
                        } else {
                            let (compact, captured) = CapturedPayload::capture(
                                artifact,
                                payload.context("fresh extraction payload missing")?,
                                profile,
                            )?;
                            (compact, Some(captured))
                        };
                        progressive.observe(&compact, captured)?;
                        Ok(compact)
                    },
                )
            },
        );
        let (mut snapshot, mut report, mut observation) = match scan_result {
            Ok(value) => value,
            Err(error) => {
                return Err(
                    record_scan_failure(&mut progressive, error).context(Stage("scan_sources"))
                );
            }
        };
        if !qualified {
            for (path, &stale) in &observation.in_use_paths {
                if stale
                    && let Some(artifact) = snapshot.artifacts.get_mut(path)
                    && let Some(retained) = artifact.retained.as_mut()
                {
                    retained.older_extractor = true;
                }
            }
        }
        report.repaired_retained_artifacts = 0;
        report.path_scoped = paths.is_some();
        if let Err(error) = progressive.check_pause() {
            return Err(record_scan_failure(&mut progressive, error));
        }
        report.extraction_workers_requested = execution.requested;
        report.execution = Some(execution_lease.plan.clone());
        report.scan_extract_us =
            u64::try_from(scan_started.elapsed().as_micros()).unwrap_or(u64::MAX);
        // An unavailable root is not a complete inventory of zero files. Preserve
        // committed evidence instead of constructing a root-wide deletion batch.
        self.require_service_sources()?;
        reach(Step::Scanned)?;
        let same_roots = self
            .scanned_roots(&roots, request.explicit)
            .and_then(|closing| {
                ensure!(
                    opening_roots.is_none() || closing.is_none() || opening_roots == closing,
                    SourceRootChanged
                );
                Ok(opening_roots.filter(|_| closing.is_some()))
            });
        let scanned_roots = match same_roots {
            Ok(roots) => roots,
            Err(error) => {
                return Err(
                    record_scan_failure(&mut progressive, error).context(Stage("scan_sources"))
                );
            }
        };
        // The final batch: files still pending, deletions and moves.
        let changes_stage = airk_core::stage_timing::scope("index.final_changes");
        let mut changes = std::mem::take(&mut progressive.batch);
        for (path, artifact) in &snapshot.artifacts {
            let same = progressive
                .snapshot
                .artifacts
                .get(path)
                .map(|old| same_artifact(old, artifact))
                .transpose()?
                .unwrap_or(false);
            if !same {
                changes.insert(
                    path.clone(),
                    ArtifactChange::Upsert(Box::new(CapturedInput::new(artifact.clone()))),
                );
            }
        }
        for path in progressive
            .snapshot
            .artifacts
            .keys()
            .filter(|p| !snapshot.artifacts.contains_key(*p))
        {
            changes.insert(path.clone(), ArtifactChange::Delete(path.clone()));
        }
        let moves = if observation.complete {
            let _stage = airk_core::stage_timing::scope("index.moves");
            compatible_moves(
                &self.store,
                progressive.stage.as_ref().map(PlainStage::read),
                &previous,
                &snapshot,
                &observation,
                &progressive.payloads,
            )?
        } else {
            Default::default()
        };
        // A move target may already be published under a fresh identity; it
        // is published again with the moved-from file's identity.
        for to in moves.keys() {
            if let Some(artifact) = snapshot.artifacts.get(to) {
                changes.entry(to.clone()).or_insert_with(|| {
                    ArtifactChange::Upsert(Box::new(CapturedInput::new(artifact.clone())))
                });
            }
        }
        drop(changes_stage);
        // The file values, refusals and check record that this scan stores.
        let complete = paths.is_none() && observation.complete;
        let observed_files = super::file_checks::observed(super::file_checks::Finished {
            checked: &observation.checked,
            stored: &stored_files,
            complete,
            skipping,
            daily,
            started_unix_ms: check_start.0,
            produced: qualified || complete,
        });
        let analysis_expired = match previous.analysis.as_ref() {
            Some(manifest) => {
                match airk_ingest::semantic::check_build_inputs(
                    &self.root,
                    manifest,
                    &self.remembered_folders(),
                ) {
                    airk_ingest::semantic::BuildInputsCheck::Valid => false,
                    airk_ingest::semantic::BuildInputsCheck::InUse(held_inputs) => {
                        for input in held_inputs {
                            if observation.complete {
                                observation.record_in_use("", &input, true);
                            } else {
                                observation.in_use_paths.entry(input).or_insert(true);
                            }
                        }
                        false
                    }
                    airk_ingest::semantic::BuildInputsCheck::Changed => true,
                }
            }
            None => false,
        };
        // A path-scoped pass looked at its hinted paths only, so it never
        // vouches for the rest of the folder.
        let reconciled = (paths.is_none() && observation.complete).then(|| ReconciledScan {
            sources: configuration.source_identity(),
            roots: scanned_roots,
            watch: request.watch,
            refresh: request.refresh,
            started_unix_ms: scan_started_unix_ms,
            completed_unix_ms: crate::unix_ms().max(scan_started_unix_ms),
            in_use_files: observation.in_use_total(),
        });
        let mut final_scan_work = intermediate.then(|| progressive.scan_work.clone());
        if let Some(work) = final_scan_work.as_mut() {
            work.finish(snapshot.artifacts.len() as u64)?;
        }
        if changes.is_empty()
            && !progressive.published_any
            && existing.is_some()
            && prior_scan_work.as_ref().is_none_or(|work| work.complete())
        {
            final_scan_work = None;
        }
        if paths.is_some()
            && !changes.is_empty()
            && let Some(prior) = &prior_scan_work
        {
            let mut work = prior.clone();
            work.adjust_complete_inventory(snapshot.artifacts.len() as u64)?;
            final_scan_work = Some(work);
        }
        let started = std::time::Instant::now();
        let recount = force_all && progressive.published_any;
        // The earlier batches of this scan carry no examination, so what was
        // stored before the scan is still stored now.
        let examinations = match reconciled {
            Some(_) => airk_store::current::source_examination::changes(
                &stored_examinations,
                &examined_sources(&observation, &catalog_sources, permanent_policy.as_deref()),
            )?,
            None => Default::default(),
        };
        let mut proof = None;
        let republished = !changes.is_empty()
            || configuration_changed
            || analysis_expired
            || final_scan_work.is_some()
            || recount;
        if republished || !examinations.is_empty() {
            let resources =
                Self::final_resources(final_scan_work.as_ref(), !republished, examinations)?;
            reach(Step::Publishing)?;
            let apply_stage = airk_core::stage_timing::scope("index.final_apply");
            let result = progressive
                .publish(
                    changes.into_values().collect(),
                    resources,
                    FinalBatch {
                        moves: Some(&moves),
                        recount,
                        reconciled,
                        observed: Some(&observed_files),
                    },
                )
                .context("publish final scanned current")?;
            progressive
                .commit_stage()
                .context("commit the refreshed index")?;
            drop(apply_stage);
            report.generation = result.commit.token.sequence;
            proof = reconciled.map(|scan| scan.bind(super::runtime::revision(result.commit.token)));
            let observed = if paths.is_some() {
                report.indexed + report.reused
            } else {
                snapshot.artifacts.len()
            } as u64;
            self.emit_progress(airk_core::readiness::IndexProgress {
                collection: String::new(),
                phase: if paths.is_some() {
                    "base_committed"
                } else {
                    "base_coverage_complete"
                },
                revision: Some(super::runtime::revision(result.commit.token).to_string()),
                processed_artifacts: observed,
                committed_artifacts: observed,
                total_artifacts: paths.is_none().then_some(snapshot.artifacts.len() as u64),
                ..Default::default()
            });
        } else {
            // Nothing to publish. The check itself is still recorded, beside
            // the publication it confirmed.
            report.generation = match reconciled {
                Some(scan) => {
                    reach(Step::Recording)?;
                    progressive.check_pause()?;
                    // The record's file values and refusals are charged to the
                    // collection's quota before they are written, and the
                    // reservation holds until the write has settled.
                    let reservation =
                        self.publication_reservation_with_limit(MAX_INDEX_RESERVATION_BYTES)?;
                    reservation.charge(observed_files.growth()?)?;
                    let recorded = self
                        .store
                        .plain_writer(&writer)?
                        .record_reconciliation(scan, &observed_files)
                        .context("record unchanged reconciliation");
                    drop(reservation);
                    let recorded = recorded?;
                    let generation = recorded.publication.generation;
                    proof = Some(recorded);
                    generation
                }
                None => self.store.plain_read()?.sequence(),
            };
        }
        // The refresh is committed. What follows only describes it. Only a
        // check whose record names its own start moves the anchor.
        if observed_files
            .checks
            .as_ref()
            .and_then(|checks| checks.checked_unix_ms)
            == Some(check_start.0)
        {
            super::file_checks::record_start(self.store.directory(), check_start);
        }
        report.current = Some(progressive.current.clone());
        report.first_ready_us = progressive.first_ready_us.or_else(|| {
            Some(u64::try_from(index_started.elapsed().as_micros()).unwrap_or(u64::MAX))
        });
        report.maintenance_error = progressive.maintenance_error.take();
        drop(progressive);
        report.discovery_readiness = self
            .store
            .plain_read()
            .and_then(|read| progress::plain_readiness(&read))
            .ok();
        report.publish_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let held_paths: std::collections::BTreeSet<String> =
            observation.in_use_paths.into_keys().collect();
        Ok((report, proof, held_paths))
    }

    /// Which directories the primary and additional roots name now. If any of
    /// them cannot be identified, that is an error where the proof is
    /// `required`, and otherwise no claim.
    fn scanned_roots(
        &self,
        roots: &std::collections::BTreeMap<String, String>,
        required: bool,
    ) -> Result<Option<Sha256Digest>> {
        let observed = reach(Step::Identifying).and_then(|()| {
            let primary = self.root.to_str().context("source root is not UTF-8")?;
            airk_ingest::root_identity::observe_roots(
                std::iter::once(primary).chain(roots.values().map(String::as_str)),
            )
        });
        match observed {
            Ok(roots) => Ok(Some(roots)),
            Err(error) if required => {
                Err(error.context(crate::service_projects::SourceUnavailable))
            }
            Err(_) => Ok(None),
        }
    }
}

/// Unique content (path, profile, size) that disappeared from one path and
/// appeared at one new path in a complete scan keeps its file identity. The
/// destination's text comes from the batch, else from the stored payload.
fn compatible_moves(
    store: &airk_store::FileStore,
    staged: Option<&PlainRead>,
    previous: &airk_core::Snapshot,
    next: &airk_core::Snapshot,
    observation: &airk_ingest::observations::ScanObservation,
    payloads: &PlainPayloads,
) -> Result<std::collections::BTreeMap<String, String>> {
    use std::collections::{BTreeMap, BTreeSet};
    ensure!(observation.complete, "incomplete current scan");
    type Key = (String, airk_core::identity::Sha256Digest, usize);
    let groups = |snapshot: &airk_core::Snapshot| -> Result<BTreeMap<Key, Vec<String>>> {
        let mut groups = BTreeMap::<Key, Vec<String>>::new();
        for artifact in snapshot.artifacts.values() {
            let profile = artifact
                .retained
                .as_ref()
                .and_then(|r| r.profile.as_ref())
                .context("move profile missing")?;
            groups
                .entry((
                    artifact.content_hash.clone(),
                    profile.identity()?,
                    artifact.bytes,
                ))
                .or_default()
                .push(artifact.path.clone());
        }
        Ok(groups)
    };
    let old = groups(previous)?;
    let new = groups(next)?;
    let stable = |path: &str| match path.strip_prefix('@').and_then(|p| p.split_once('/')) {
        Some((alias, _))
            if previous.roots.contains_key(alias) || next.roots.contains_key(alias) =>
        {
            previous
                .roots
                .get(alias)
                .is_some_and(|root| next.roots.get(alias) == Some(root))
        }
        _ => previous.root == next.root,
    };
    let mut moves = BTreeMap::new();
    let mut read = None;
    for (identity, paths) in old {
        if paths.len() != 1 || identity.2 < 64 {
            continue;
        }
        let from = &paths[0];
        let Some(to) = new.get(&identity).filter(|p| p.len() == 1).map(|p| &p[0]) else {
            continue;
        };
        if next.artifacts.contains_key(from)
            || previous.artifacts.contains_key(to)
            || !stable(from)
            || !stable(to)
            || observation.disappeared.get(from)
                != Some(&airk_ingest::observations::DisappearanceCause::DeletedObserved)
        {
            continue;
        }
        let stored;
        let chunks = match payloads.get(to) {
            Some(captured) => &captured.artifact.chunks,
            None => {
                // Only an open stage has the payloads of its own batches.
                let read = match staged {
                    Some(staged) => staged,
                    None => {
                        if read.is_none() {
                            read = Some(store.plain_read()?);
                        }
                        read.as_ref().expect("opened above")
                    }
                };
                stored = read.captured(&next.artifacts[to])?;
                &stored.artifact.chunks
            }
        };
        let mut words = BTreeSet::new();
        for chunk in chunks {
            for word in chunk
                .text
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() >= 2)
            {
                words.insert(word.to_lowercase());
                if words.len() >= 8 {
                    break;
                }
            }
            if words.len() >= 8 {
                break;
            }
        }
        let boilerplate = chunks.iter().all(|chunk| {
            let text = chunk.text.to_lowercase();
            text.trim().is_empty()
                || text.contains("all rights reserved")
                || text.contains("permission is hereby granted")
                || text.contains("spdx-license-identifier") && text.lines().count() <= 2
        });
        if words.len() >= 8 && !boilerplate {
            moves.insert(to.clone(), from.clone());
        }
    }
    Ok(moves)
}

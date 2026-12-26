// SPDX-License-Identifier: Apache-2.0
//! One changed-path publication into the plain index: one SQLite transaction.
//!
//! Every publication of the current index goes through `CurrentUpdater` and
//! becomes one `PlainWriter::publish`. Extraction payloads travel with the
//! batch (`PlainPayloads`); a caller without them (producer imports, policy
//! trims) reuses the payload already stored for the file.
use airk_core::index_freshness::ReconciledScan;
use airk_store::{
    FileStore, WriterLock,
    current::{
        ArtifactChange, CurrentCommit, CurrentScope, MAX_PENDING_INPUTS,
        graph::GraphStatistics,
        plain_writer::{
            CapturedPayload, PlainChange, PlainPublication, PlainRead, PlainResource, PlainStage,
            PlainUpsert,
        },
    },
    quota::{Quota, Reservation},
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

/// Extractions captured by the scan, by path, waiting for their batch.
pub(crate) type PlainPayloads = BTreeMap<String, CapturedPayload>;

pub struct LexicalPublicationWork {
    pub changed: airk_store::current::lexical::LexicalWork,
}

pub struct CurrentUpdateResult {
    pub commit: CurrentCommit,
    pub lexical: LexicalPublicationWork,
    pub graph: GraphStatistics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurrentUpdateStage {
    Prepared,
    Applying,
    Committed,
}

/// The caller owns the ordinary collection writer lock across planning and
/// publication. No live source is opened.
pub struct CurrentUpdater<'a> {
    pub store: &'a FileStore,
    pub quota: &'a Quota,
    pub scope: &'a CurrentScope,
    pub writer: &'a WriterLock,
    pub reservation: &'a Reservation,
    /// Applied configuration travels in the same transaction.
    pub configuration: Option<&'a airk_store::current::collection::CollectionConfiguration>,
}

fn path(change: &ArtifactChange) -> &str {
    match change {
        ArtifactChange::Upsert(input) => &input.artifact.path,
        ArtifactChange::Delete(path) => path,
    }
}

/// Options of one plain publication beyond its changes and resources.
#[derive(Default)]
pub(crate) struct PlainOptions<'a> {
    pub payloads: PlainPayloads,
    pub moves: Option<&'a BTreeMap<String, String>>,
    /// Recount every file after this batch (a configuration change).
    pub recount: bool,
    /// Set only for the final batch of a complete scan of every root.
    pub reconciled: Option<ReconciledScan>,
    /// What the scan's final batch writes about its files.
    pub observed: Option<&'a airk_store::current::file_checks::ObservedFiles>,
    /// Add the batch to this open publication instead of committing it. The
    /// stage's owner reports it as committed once the whole stage is.
    pub stage: Option<&'a mut PlainStage>,
}

impl CurrentUpdater<'_> {
    /// Apply a bounded sorted batch. An empty/no-op scan is handled by the
    /// caller without publication; an explicit full rebuild supplies all paths.
    pub fn apply(&self, changes: &[ArtifactChange]) -> Result<CurrentUpdateResult> {
        self.apply_observed(changes, &mut |_| {})
    }

    /// Progress notifications occur only after their durable boundary. An
    /// observer cannot veto a successful commit; it must not reenter the store
    /// while the writer gate is held.
    pub fn apply_observed(
        &self,
        changes: &[ArtifactChange],
        observer: &mut dyn FnMut(CurrentUpdateStage),
    ) -> Result<CurrentUpdateResult> {
        self.apply_plain(changes, vec![], PlainOptions::default(), observer, None)
    }

    pub fn apply_with_resources(
        &self,
        changes: &[ArtifactChange],
        resources: Vec<PlainResource>,
    ) -> Result<CurrentUpdateResult> {
        self.apply_plain(
            changes,
            resources,
            PlainOptions::default(),
            &mut |_| {},
            None,
        )
    }

    /// Apply changes with incremental pre-commit progress (`prepared_changes`
    /// for removed files, `verified_objects` for reclaimed payloads) inside the
    /// open SQLite transaction. `committed_changes` advances only after the
    /// transaction commits (Decision 196).
    pub fn apply_with_resources_progress(
        &self,
        changes: &[ArtifactChange],
        resources: Vec<PlainResource>,
        on_progress: &mut dyn FnMut(airk_store::index::BatchProgress) -> Result<()>,
    ) -> Result<CurrentUpdateResult> {
        self.apply_plain(
            changes,
            resources,
            PlainOptions::default(),
            &mut |_| {},
            Some(on_progress),
        )
    }

    /// One scan batch, with the extractions the scan captured for it.
    pub(crate) fn apply_scanned(
        &self,
        changes: &[ArtifactChange],
        resources: Vec<PlainResource>,
        options: PlainOptions<'_>,
    ) -> Result<CurrentUpdateResult> {
        self.apply_plain(changes, resources, options, &mut |_| {}, None)
    }

    fn apply_plain(
        &self,
        changes: &[ArtifactChange],
        resources: Vec<PlainResource>,
        mut options: PlainOptions<'_>,
        observer: &mut dyn FnMut(CurrentUpdateStage),
        mut on_progress: Option<&mut dyn FnMut(airk_store::index::BatchProgress) -> Result<()>>,
    ) -> Result<CurrentUpdateResult> {
        let _publish = airk_core::stage_timing::scope("publish");
        crate::service_execution::progress_phase(airk_core::service_progress::WorkPhase::Preparing);
        ensure!(
            changes.len() <= MAX_PENDING_INPUTS
                && changes
                    .windows(2)
                    .all(|pair| path(&pair[0]) < path(&pair[1])),
            "invalid current changed-path batch"
        );
        if !self.store.plain_index_present()? {
            let configuration = self
                .configuration
                .context("the index is not initialized; run airk index refresh")?;
            self.store
                .plain_create(self.writer, self.scope, configuration)?;
        }
        let mut stage = options.stage.take();
        let (plain, resources) = match &stage {
            Some(stage) => self.plain_batch(stage.read(), changes, resources, &mut options)?,
            None => {
                self.plain_batch(&self.store.plain_read()?, changes, resources, &mut options)?
            }
        };
        let mut writer = match stage {
            Some(_) => None,
            None => Some(
                self.store
                    .plain_writer(self.writer)?
                    .with_reservation(self.reservation),
            ),
        };
        let mut incrementally_prepared = 0u64;
        if on_progress.is_none() {
            crate::service_execution::progress_prepared(changes.len() as u64);
            observer(CurrentUpdateStage::Prepared);
            crate::service_execution::progress_phase(
                airk_core::service_progress::WorkPhase::Publishing,
            );
            observer(CurrentUpdateStage::Applying);
        } else {
            observer(CurrentUpdateStage::Prepared);
            observer(CurrentUpdateStage::Applying);
        }
        let publication = PlainPublication {
            changes: plain,
            resources,
            configuration: self.configuration,
            recount: options.recount,
        };
        let none = Default::default();
        let observed = options.observed.unwrap_or(&none);
        let committed = match (&mut stage, &mut writer) {
            (Some(stage), _) => {
                stage.publish_reserved(publication, options.reconciled, observed, self.reservation)
            }
            (None, Some(writer)) => match on_progress.as_deref_mut() {
                Some(callback) => {
                    let mut wrapped = |event: airk_store::index::BatchProgress| -> Result<()> {
                        callback(event)?;
                        if let airk_store::index::BatchProgress::FilesRemoved(delta) = event {
                            incrementally_prepared = incrementally_prepared.saturating_add(delta);
                        }
                        Ok(())
                    };
                    writer.publish_final_with_progress(
                        publication,
                        options.reconciled,
                        observed,
                        &mut wrapped,
                    )
                }
                None => writer.publish_final(publication, options.reconciled, observed),
            },
            (None, None) => unreachable!("a batch has a stage or a writer"),
        }
        .context("publish current batch")?;
        if on_progress.is_some() {
            let remaining = (changes.len() as u64).saturating_sub(incrementally_prepared);
            if remaining > 0 {
                crate::service_execution::progress_prepared(remaining);
            }
            crate::service_execution::progress_phase(
                airk_core::service_progress::WorkPhase::Publishing,
            );
        }
        if stage.is_none() {
            crate::service_execution::progress_committed(changes.len() as u64);
            observer(CurrentUpdateStage::Committed);
        }
        Ok(CurrentUpdateResult {
            commit: CurrentCommit {
                token: committed.token,
                maintenance_error: None,
            },
            lexical: LexicalPublicationWork {
                changed: airk_store::current::lexical::LexicalWork {
                    changed_artifacts: committed.changed_artifacts,
                    added_documents: committed.chunks_added,
                },
            },
            graph: GraphStatistics::default(),
        })
    }

    /// The batch's rows, worked out against the publication it follows.
    fn plain_batch(
        &self,
        read: &PlainRead,
        changes: &[ArtifactChange],
        resources: Vec<PlainResource>,
        options: &mut PlainOptions<'_>,
    ) -> Result<(Vec<PlainChange>, Vec<PlainResource>)> {
        ensure!(
            read.scope() == self.scope,
            "current publication scope differs from the index"
        );
        let applied = read.collection_state()?;
        let configuration = self
            .configuration
            .or(applied.as_ref().map(|state| &state.configuration));
        let next = read
            .sequence()
            .checked_add(1)
            .context("current sequence overflow")?;
        let resources = self.plain_resources(read, resources, changes, next)?;
        let roots = configuration.map(|c| c.roots.clone()).unwrap_or_default();
        let mut plain = Vec::with_capacity(changes.len());
        let mut metadata_bytes = 0usize;
        for change in changes {
            match change {
                ArtifactChange::Delete(path) => plain.push(PlainChange::Delete(path.clone())),
                ArtifactChange::Upsert(input) => {
                    let artifact = &input.artifact;
                    let captured = match options.payloads.remove(&artifact.path) {
                        Some(captured) => captured,
                        None => self.stored_payload(read, artifact)?,
                    };
                    let moved = options.moves.and_then(|moves| moves.get(&artifact.path));
                    let file = {
                        let _stage = airk_core::stage_timing::scope("publish.metadata");
                        super::metadata::prepare(
                            read,
                            &roots,
                            input,
                            &captured,
                            moved.map(String::as_str),
                            next,
                        )
                        .context("prepare current metadata")?
                    };
                    metadata_bytes = metadata_bytes
                        .checked_add(serde_json::to_vec(&file)?.len())
                        .context("current metadata budget overflow")?;
                    ensure!(
                        metadata_bytes <= airk_store::current::MAX_CURRENT_METADATA_READ_BYTES,
                        "current captured metadata admission exceeded"
                    );
                    plain.push(PlainChange::Upsert(Box::new(PlainUpsert {
                        input: input.as_ref().clone(),
                        file,
                        captured,
                    })));
                }
            }
        }
        Ok((plain, resources))
    }

    /// The batch form of an extraction that the caller did not capture: the
    /// payload this index stores under the record's digest.
    fn stored_payload(
        &self,
        read: &PlainRead,
        artifact: &airk_core::Artifact,
    ) -> Result<CapturedPayload> {
        let mut compact = artifact.clone();
        compact.chunks.clear();
        compact.facts.clear();
        read.captured(&compact)
            .context("extraction payload unavailable; rebuild the index")
    }
    /// Resource bodies for the batch. The source-control witness is bound to
    /// the publication it describes, as before.
    pub(super) fn plain_resources(
        &self,
        read: &PlainRead,
        resources: Vec<PlainResource>,
        changes: &[ArtifactChange],
        next: u64,
    ) -> Result<Vec<PlainResource>> {
        let control_key = airk_core::source_control::CONTROL_BASELINE_RESOURCE;
        let mut keys = std::collections::BTreeSet::new();
        let mut plain = Vec::with_capacity(resources.len() + 1);
        for PlainResource { key, body } in resources {
            ensure!(
                airk_store::current::resources::is_known(&key) && keys.insert(key.clone()),
                "unknown or duplicate current resource"
            );
            ensure!(
                body.as_ref().is_none_or(|body| {
                    body.len() <= airk_store::current::resources::MAX_RESOURCE_BYTES
                }),
                "current resource exceeds byte budget"
            );
            if key == "embedding-cache" {
                continue;
            }
            let body = if key == control_key {
                body.map(|bytes| self.bind_control(&bytes, next))
                    .transpose()?
            } else {
                body
            };
            plain.push(PlainResource { key, body });
        }
        if !keys.contains(control_key) {
            let pure_semantic = changes.is_empty()
                && self.configuration.is_none()
                && !keys.is_empty()
                && keys.iter().all(|key| {
                    matches!(
                        key.as_str(),
                        "semantic-work" | "semantic-policy" | "embedding-cache"
                    )
                });
            let mut carried = None;
            if pure_semantic && let Some(bytes) = read.resource(control_key)? {
                let baseline: airk_core::source_control::SourceControlBaseline =
                    serde_json::from_slice(&bytes)?;
                baseline.validate()?;
                let same_configuration = read.collection_state()?.is_some_and(|state| {
                    serde_json::to_vec(&state.configuration).is_ok_and(|configuration| {
                        baseline.configuration
                            == airk_core::identity::framed_digest(
                                b"airk/refresh-applied-configuration/1",
                                &[&configuration],
                            )
                    })
                });
                if same_configuration
                    && baseline.matches_publication(read.scope().incarnation, read.sequence())
                {
                    carried = Some(self.bind_control(&bytes, next)?);
                }
            }
            plain.push(PlainResource {
                key: control_key.into(),
                body: carried,
            });
        }
        Ok(plain)
    }

    fn bind_control(&self, bytes: &[u8], next: u64) -> Result<Vec<u8>> {
        ensure!(
            bytes.len() <= airk_core::source_control::MAX_CONTROL_BASELINE_BYTES,
            "retained control witness exceeds bound"
        );
        let mut baseline: airk_core::source_control::SourceControlBaseline =
            serde_json::from_slice(bytes)?;
        baseline.validate()?;
        ensure!(
            serde_json::to_vec(&baseline)? == bytes,
            "noncanonical retained control baseline"
        );
        baseline.bind_publication(self.scope.incarnation, next)?;
        Ok(serde_json::to_vec(&baseline)?)
    }
}

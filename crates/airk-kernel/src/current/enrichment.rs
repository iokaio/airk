// SPDX-License-Identifier: Apache-2.0
//! Durable source-bound semantic work for the current index.
use super::{CurrentUpdater, SemanticUpdate};
use crate::Kernel;
use airk_core::readiness::{
    DefaultSearchPolicy, DiscoveryReadiness, SemanticReadiness, SemanticState,
};
use airk_core::{Snapshot, identity::Sha256Digest, vector_selection::VectorSelectionPolicy};
use airk_retrieval::model::{EmbeddingCacheContext, EmbeddingCacheStats, EmbeddingModel};
use airk_store::{
    FileStore,
    current::{
        ArtifactChange, CapturedInput, CurrentRead, MAX_PENDING_INPUTS,
        collection::CollectionState, plain_writer::PlainRead, resources::ResourceChange,
    },
    quota::Reservation,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) use airk_store::current::semantic_work::{PendingArtifact, SemanticWork};
use airk_store::current::semantic_work::{
    RecomputeBoundary, SEMANTIC_WORK_RESOURCE as KEY, StaleVectorRegeneration,
    incomplete_regeneration_count, incomplete_regeneration_message,
};
const POLICY_KEY: &str = "semantic-policy";

#[derive(Debug)]
pub(super) struct DrainOutcome {
    generation: Option<u64>,
    pub(super) publication: Option<PublicationReadiness>,
    pub(super) maintenance_error: Option<String>,
    yield_to_source: bool,
}

/// A single committed publication sampled while its writer still owns it.
#[derive(Debug)]
pub(super) struct PublicationReadiness {
    pub(super) token: airk_store::current::CurrentToken,
    vectors: u64,
    vector_eligible: u64,
    vector_excluded: u64,
    semantic: SemanticReadiness,
    discovery: DiscoveryReadiness,
    observed: std::time::Instant,
}

impl PublicationReadiness {
    pub(super) fn read(read: &PlainRead, store: &FileStore) -> Result<Self> {
        let counts = read
            .collection_state()?
            .context("current configuration missing")?
            .counts;
        Ok(Self {
            token: read.token(),
            vectors: read.reader().vector_setup()?.map_or(0, |(_, _, rows)| rows),
            vector_eligible: counts.vector_eligible,
            vector_excluded: counts.vector_excluded,
            semantic: plain_readiness(read, store)?,
            discovery: super::progress::plain_readiness(read)?,
            observed: std::time::Instant::now(),
        })
    }

    pub(super) fn report(self, report: &mut airk_ingest::IndexReport, started: std::time::Instant) {
        report.generation = self.token.sequence;
        report.indexed_vectors = Some(self.vectors);
        report.vector_eligible_artifacts = self.vector_eligible;
        report.vector_excluded_artifacts = self.vector_excluded;
        report.fully_ready_us = (self.semantic.state == SemanticState::Ready).then(|| {
            u64::try_from(self.observed.duration_since(started).as_micros()).unwrap_or(u64::MAX)
        });
        report.semantic_readiness = Some(self.semantic);
        report.discovery_readiness = Some(self.discovery);
    }
}

/// The generation observed by resume and any post-commit maintenance warning.
#[derive(Debug, serde::Serialize)]
pub struct EnrichmentResumeOutcome {
    pub generation: Option<u64>,
    pub maintenance_error: Option<String>,
}

impl EnrichmentResumeOutcome {
    fn observed(generation: Option<u64>) -> Self {
        Self {
            generation,
            maintenance_error: None,
        }
    }
}

/// The outcome is independent of a later status read, including when no
/// semantic work was queued for the replacement.
pub struct SemanticReplacement {
    pub revision: Option<airk_core::identity::RevisionToken>,
    pub maintenance_error: Option<String>,
}

/// Keep model loading and inference under the same admitted resource lease.
pub(super) struct DrainAdmission<'a> {
    pub(super) execution: &'a crate::execution::ExecutionLease,
    pub(super) deadline: Option<std::time::Instant>,
    pub(super) expected_publication: Option<airk_store::current::CurrentToken>,
}

pub(crate) fn now_unix_ms() -> Result<u64> {
    Ok(u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSearchPolicy {
    version: u32,
    policy: DefaultSearchPolicy,
}

pub(super) fn read_policy(read: &CurrentRead, store: &FileStore) -> Result<DefaultSearchPolicy> {
    let Some(bytes) = read.resource(store, POLICY_KEY)? else {
        return Ok(DefaultSearchPolicy::default());
    };
    let state: SavedSearchPolicy = serde_json::from_slice(&bytes)?;
    ensure!(
        state.version == 1 && serde_json::to_vec(&state)? == bytes,
        "invalid saved semantic search policy"
    );
    Ok(state.policy)
}

pub(super) fn read_work(read: &CurrentRead, store: &FileStore) -> Result<Option<SemanticWork>> {
    read.resource(store, KEY)?
        .as_deref()
        .map(SemanticWork::from_bytes)
        .transpose()
        .context("read current semantic work")
}

/// Preserve only admitted pending semantic work across a source-only removal.
/// Artifact counts remain exact; unit counts cannot be subtracted from shared
/// vector nodes and therefore remain explicitly unknown after the policy change.
pub(crate) fn trim_work_resource(
    read: &CurrentRead,
    store: &FileStore,
    writer: &airk_store::WriterLock,
    reservation: &Reservation,
    removed: &std::collections::BTreeSet<String>,
    selected_artifacts: u64,
) -> Result<Option<ResourceChange>> {
    let Some(mut work) = read_work(read, store)? else {
        return Ok(None);
    };
    work.pending.retain(|item| !removed.contains(&item.path));
    ensure!(
        selected_artifacts >= work.pending.len() as u64,
        "policy semantic work exceeds retained eligible files"
    );
    work.selected_artifacts = selected_artifacts;
    work.completed_artifacts = selected_artifacts - work.pending.len() as u64;
    work.selected_units = None;
    work.completed_units = 0;
    work.all_units_countable = false;
    work.fully_ready_unix_ms = if work.pending.is_empty() {
        Some(now_unix_ms()?)
    } else {
        None
    };
    Ok(Some(work.resource_change(store, writer, reservation)?))
}

pub(crate) fn readiness(read: &CurrentRead, store: &FileStore) -> Result<SemanticReadiness> {
    let policy = read_policy(read, store)?;
    let state = read
        .collection_state()?
        .context("current configuration missing")?;
    readiness_with_state(read, store, &state, policy)
}

/// Reuse scalar metadata from this exact authorized read; callers retain policy-read ordering.
fn graph_specification_readiness(
    graph: &airk_core::graph_storage::GraphScope,
    dimensions: usize,
    state: &CollectionState,
    policy: DefaultSearchPolicy,
) -> Result<Option<SemanticReadiness>> {
    let Some(model) = state.configuration.model.as_ref() else {
        return Ok(None);
    };
    if graph.specification
        == airk_retrieval::vector::mutable::specification(dimensions, model.pipeline_digest)?
        && graph.record_bytes == airk_retrieval::vector::mutable::record_bytes(dimensions)?
    {
        return Ok(None);
    }
    Ok(Some(SemanticReadiness{version:1,state:SemanticState::Unavailable,
        default_search_policy:policy,selected_artifacts:state.counts.vector_eligible,
        completed_artifacts:0,selected_units:None,completed_units:0,
        first_ready_unix_ms:None,fully_ready_unix_ms:None,
        selection_digest:Some(state.configuration.vector_selection.digest()?),
        pipeline_digest:Some(model.pipeline_digest),
        failure:Some("The saved vector graph requires regeneration. Rebuild the index before using semantic search.".into())}))
}

pub(super) fn readiness_with_state(
    read: &CurrentRead,
    store: &FileStore,
    state: &CollectionState,
    policy: DefaultSearchPolicy,
) -> Result<SemanticReadiness> {
    if crate::shared_models::semantic_upgrade_pending(store, state.configuration.model.as_ref())? {
        return Ok(SemanticReadiness {
            version: 1,
            state: SemanticState::Pending,
            default_search_policy: policy,
            selected_artifacts: state.counts.vector_eligible,
            completed_artifacts: 0,
            selected_units: None,
            completed_units: 0,
            first_ready_unix_ms: None,
            fully_ready_unix_ms: None,
            selection_digest: Some(state.configuration.vector_selection.digest()?),
            pipeline_digest: store.shared_model_default().map(|o| o.pipeline_digest),
            failure: None,
        });
    }
    // Bounded authenticated manifest metadata only; never open weights, graph
    // records, source bytes or a model session while observing readiness.
    if read.head().graph_head.allocated_count != 0
        && let Some(model) = state.configuration.model.as_ref()
    {
        let descriptor = crate::shared_models::descriptor(store, model)?;
        if let Some(unavailable) = graph_specification_readiness(
            &read.head().graph_head.scope,
            usize::try_from(descriptor.dimensions)?,
            state,
            policy,
        )? {
            return Ok(unavailable);
        }
    }
    if let Some(work) = read_work(read, store)? {
        return work_readiness(&work, state, policy, || read.pending_vector_count());
    }
    let c = &state.configuration;
    let enabled = c.model.is_some();
    Ok(SemanticReadiness {
        version: 1,
        state: if enabled {
            SemanticState::Ready
        } else {
            SemanticState::Disabled
        },
        default_search_policy: policy,
        selected_artifacts: if enabled {
            state.counts.vector_eligible
        } else {
            0
        },
        completed_artifacts: if enabled {
            state.counts.vector_eligible
        } else {
            0
        },
        selected_units: None,
        completed_units: 0,
        first_ready_unix_ms: None,
        fully_ready_unix_ms: None,
        selection_digest: Some(c.vector_selection.digest()?),
        pipeline_digest: c.model.as_ref().map(|m| m.pipeline_digest),
        failure: None,
    })
}

/// The semantic work stored in the plain index, for the write side.
pub(super) fn read_plain_work(read: &PlainRead) -> Result<Option<SemanticWork>> {
    read.resource(KEY)?
        .as_deref()
        .map(SemanticWork::from_bytes)
        .transpose()
        .context("read current semantic work")
}

/// Semantic readiness of the plain index. Vectors are not computed yet, so a
/// configured model reports its work queue (pending or partial).
pub(super) fn plain_readiness(read: &PlainRead, store: &FileStore) -> Result<SemanticReadiness> {
    let policy = match read.resource(POLICY_KEY)? {
        Some(bytes) => {
            let state: SavedSearchPolicy = serde_json::from_slice(&bytes)?;
            ensure!(
                state.version == 1 && serde_json::to_vec(&state)? == bytes,
                "invalid saved semantic search policy"
            );
            state.policy
        }
        None => DefaultSearchPolicy::default(),
    };
    let state = read
        .collection_state()?
        .context("current configuration missing")?;
    if crate::shared_models::semantic_upgrade_pending(store, state.configuration.model.as_ref())? {
        return Ok(SemanticReadiness {
            version: 1,
            state: SemanticState::Pending,
            default_search_policy: policy,
            selected_artifacts: state.counts.vector_eligible,
            completed_artifacts: 0,
            selected_units: None,
            completed_units: 0,
            first_ready_unix_ms: None,
            fully_ready_unix_ms: None,
            selection_digest: Some(state.configuration.vector_selection.digest()?),
            pipeline_digest: store.shared_model_default().map(|o| o.pipeline_digest),
            failure: None,
        });
    }
    if let Some(work) = read_plain_work(read)? {
        return work_readiness(&work, &state, policy, || {
            read.reader()
                .vector_state_count(airk_store::index::VectorState::Pending)
        });
    }
    let c = &state.configuration;
    let enabled = c.model.is_some();
    Ok(SemanticReadiness {
        version: 1,
        state: if enabled {
            SemanticState::Ready
        } else {
            SemanticState::Disabled
        },
        default_search_policy: policy,
        selected_artifacts: if enabled {
            state.counts.vector_eligible
        } else {
            0
        },
        completed_artifacts: if enabled {
            state.counts.vector_eligible
        } else {
            0
        },
        selected_units: None,
        completed_units: 0,
        first_ready_unix_ms: None,
        fully_ready_unix_ms: None,
        selection_digest: Some(c.vector_selection.digest()?),
        pipeline_digest: c.model.as_ref().map(|m| m.pipeline_digest),
        failure: None,
    })
}

fn work_readiness(
    work: &SemanticWork,
    state: &CollectionState,
    policy: DefaultSearchPolicy,
    pending: impl FnOnce() -> Result<u64>,
) -> Result<SemanticReadiness> {
    let mut status = work.readiness(policy);
    if work.regeneration_job.is_some() && work.pending.is_empty() {
        let pending = pending()?;
        if pending > 0 {
            status.selected_artifacts = state.counts.vector_eligible;
            status.completed_artifacts = status
                .selected_artifacts
                .checked_sub(pending)
                .context("ordinary semantic work exceeds eligible file count")?;
            status.selected_units = None;
            status.fully_ready_unix_ms = None;
            if status.failure.is_none() {
                status.state = if status.completed_artifacts == 0 {
                    SemanticState::Pending
                } else {
                    SemanticState::Partial
                };
            }
        }
    }
    Ok(status)
}

fn deferred_failure(work: &SemanticWork) -> Option<String> {
    work.failure
        .as_ref()
        .filter(|message| incomplete_regeneration_count(message).is_some())
        .cloned()
}

/// The Store already records ordinary pending files in the same transaction
/// as the source publication. Use that inventory after the approved repair
/// finishes so new bytes never enter its authorization.
fn ordinary_work_after_repair(
    read: &PlainRead,
    mut work: SemanticWork,
    state: &CollectionState,
) -> Result<Option<SemanticWork>> {
    if work.regeneration_job.is_none() {
        return Ok(None);
    }
    let mut after = None;
    loop {
        let paths = read.reader().pending_vectors(after.as_deref(), 4096)?;
        if paths.is_empty() {
            break;
        }
        after = paths.last().cloned();
        ensure!(
            work.pending.len() + paths.len() <= MAX_PENDING_INPUTS,
            "ordinary semantic pending admission exceeded"
        );
        for path in paths {
            let artifact = read.input(&path)?.context("pending file missing")?.artifact;
            let extraction_object = artifact
                .retained
                .as_ref()
                .context("pending extraction missing")?
                .object
                .parse()?;
            work.pending.push(PendingArtifact {
                path,
                source_hash: artifact.content_hash.parse()?,
                extraction_object,
            });
        }
    }
    if work.pending.is_empty() {
        return Ok(None);
    }
    work.selected_artifacts = state.counts.vector_eligible;
    work.completed_artifacts = work
        .selected_artifacts
        .checked_sub(work.pending.len() as u64)
        .context("ordinary semantic work exceeds eligible files")?;
    work.regeneration_job = None;
    work.recompute_boundary = None;
    work.force_recompute = false;
    work.selected_units = None;
    work.all_units_countable = work.completed_artifacts == 0;
    work.completed_units = 0;
    work.fully_ready_unix_ms = None;
    work.failure = deferred_failure(&work);
    work.validate()?;
    Ok(Some(work))
}

pub(super) fn prepare_work(
    snapshot: &Snapshot,
    changes: &BTreeMap<String, ArtifactChange>,
    previous: Option<&SemanticWork>,
    selection: &VectorSelectionPolicy,
    pipeline_digest: Sha256Digest,
    full: bool,
) -> Result<SemanticWork> {
    let selection_digest = selection.digest()?;
    let compatible = previous.filter(|prior| {
        prior.pipeline_digest == pipeline_digest && prior.selection_digest == selection_digest
    });
    if let Some(prior) = compatible.filter(|work| work.regeneration_job.is_some()) {
        let mut work = prior.clone();
        work.pending.retain(|item| {
            snapshot.artifacts.get(&item.path).is_some_and(|artifact| {
                artifact.content_hash == item.source_hash.to_string()
                    && artifact.retained.as_ref().is_some_and(|reference| {
                        reference.object == item.extraction_object.to_string()
                    })
            })
        });
        work.selected_artifacts = work.completed_artifacts + work.pending.len() as u64;
        if work.pending.is_empty() && work.fully_ready_unix_ms.is_none() {
            work.fully_ready_unix_ms = Some(now_unix_ms()?);
        }
        work.validate()?;
        return Ok(work);
    }
    let previous_pending = compatible
        .map(|prior| {
            prior
                .pending
                .iter()
                .map(|item| (item.path.as_str(), item))
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    let mut selected_artifacts = 0u64;
    let mut pending = Vec::new();
    for (path, artifact) in &snapshot.artifacts {
        let retained = artifact
            .retained
            .as_ref()
            .context("semantic work extraction missing")?;
        let profile = retained
            .profile
            .as_ref()
            .context("semantic work profile missing")?;
        if !selection
            .decision(path, profile, &artifact.language)?
            .eligible
        {
            continue;
        }
        selected_artifacts += 1;
        let current = PendingArtifact {
            path: path.clone(),
            source_hash: artifact.content_hash.parse()?,
            extraction_object: retained.object.parse()?,
        };
        if changes.contains_key(path)
            || previous_pending.get(path.as_str()).is_some_and(|prior| {
                prior.source_hash == current.source_hash
                    && prior.extraction_object == current.extraction_object
            })
        {
            pending.push(current);
        }
    }
    ensure!(
        pending.len() <= MAX_PENDING_INPUTS,
        "semantic work admission exceeded"
    );
    let unchanged = changes.is_empty() && compatible.is_some();
    let all_units_countable = pending.len() as u64 == selected_artifacts;
    let work = SemanticWork {
        version: 1,
        selection_digest,
        pipeline_digest,
        selected_artifacts,
        completed_artifacts: selected_artifacts - pending.len() as u64,
        selected_units: if unchanged {
            compatible.and_then(|p| p.selected_units)
        } else {
            None
        },
        completed_units: if unchanged {
            compatible.map_or(0, |p| p.completed_units)
        } else {
            0
        },
        all_units_countable: if unchanged {
            compatible.is_some_and(|p| p.all_units_countable)
        } else {
            all_units_countable
        },
        force_recompute: full
            || compatible.is_some_and(|p| p.force_recompute && !p.pending.is_empty()),
        first_ready_unix_ms: if unchanged {
            compatible.map_or(now_unix_ms()?, |p| p.first_ready_unix_ms)
        } else {
            now_unix_ms()?
        },
        fully_ready_unix_ms: if unchanged {
            compatible.and_then(|p| p.fully_ready_unix_ms)
        } else if pending.is_empty() {
            Some(now_unix_ms()?)
        } else {
            None
        },
        pending,
        failure: previous
            .filter(|prior| prior.pipeline_digest == pipeline_digest)
            .and_then(deferred_failure),
        regeneration_job: None,
        recompute_boundary: None,
    };
    work.validate()?;
    Ok(work)
}

impl Kernel {
    /// Replace obsolete semantic state using retained source evidence. This is
    /// one publication: text/facts survive; the old graph and embedding cache
    /// are retired together before any new vectors are admitted.
    pub fn upgrade_service_semantics(&self) -> Result<SemanticReplacement> {
        self.source_policy_for_work()?;
        self.require_current_vector_engine()?;
        ensure!(
            self.is_service_collection(),
            "service project owner required"
        );
        let enabled = self.vectors_enabled()?;
        if enabled {
            self.select_service_bundled_model()?;
        } else {
            self.clear_service_model_selection()?;
        }
        self.replace_semantic_state()
    }

    fn replace_semantic_state(&self) -> Result<SemanticReplacement> {
        let enabled = self.vectors_enabled()?;
        let Some(scope) = self.current_scope()? else {
            return Ok(SemanticReplacement {
                revision: None,
                maintenance_error: None,
            });
        };
        let quota = self.collection_quota()?;
        super::recover_current(&self.store, &quota, &scope)?;
        let writer = self.store.lock()?;
        let read = self.store.current_build_read(&scope, &writer)?;
        let mut configuration = read
            .collection_state()?
            .context("current configuration missing")?
            .configuration;
        let objects = self.configured_model_objects(false)?;
        if configuration.model == objects {
            return Ok(SemanticReplacement {
                revision: Some(super::runtime::revision(read.token()?)),
                maintenance_error: None,
            });
        }
        let snapshot = self.current_scan_projection(&read)?;
        let selection = self.vector_selection()?;
        let reservation = self.publication_reservation()?;
        if let Some(objects) = &objects {
            self.retain_configured_model(objects, &reservation)?;
        }
        let model = objects
            .as_ref()
            .map(|o| self.open_configured_model(o))
            .transpose()?;
        let mut pending = Vec::new();
        for (path, artifact) in &snapshot.artifacts {
            crate::service_execution::checkpoint()?;
            let retained = artifact
                .retained
                .as_ref()
                .context("retained extraction missing")?;
            if enabled
                && selection
                    .decision(
                        path,
                        retained
                            .profile
                            .as_ref()
                            .context("retained profile missing")?,
                        &artifact.language,
                    )?
                    .eligible
            {
                pending.push(PendingArtifact {
                    path: path.clone(),
                    source_hash: artifact.content_hash.parse()?,
                    extraction_object: retained.object.parse()?,
                });
            }
        }
        ensure!(
            pending.len() <= MAX_PENDING_INPUTS,
            "semantic upgrade admission exceeded"
        );
        configuration.model = objects.clone();
        configuration.vector_selection = selection.clone();
        let now = now_unix_ms()?;
        let selection_digest = selection.digest()?;
        let work = objects.as_ref().map(|o| SemanticWork {
            version: 1,
            pipeline_digest: o.pipeline_digest,
            selection_digest,
            selected_artifacts: pending.len() as u64,
            completed_artifacts: 0,
            selected_units: None,
            completed_units: 0,
            all_units_countable: true,
            force_recompute: true,
            first_ready_unix_ms: now,
            fully_ready_unix_ms: pending.is_empty().then_some(now),
            pending,
            failure: None,
            regeneration_job: None,
            recompute_boundary: None,
        });
        drop(read);
        let resources = [
            match work {
                Some(work) => work.resource_change(&self.store, &writer, &reservation)?,
                None => ResourceChange {
                    key: KEY.into(),
                    reference: None,
                },
            },
            ResourceChange {
                key: "embedding-cache".into(),
                reference: None,
            },
        ];
        let mut stats = EmbeddingCacheStats::default();
        let semantic = model
            .as_ref()
            .zip(objects)
            .map(|(model, objects)| SemanticUpdate {
                model,
                objects,
                selection: &selection,
                defer: true,
                cache: EmbeddingCacheContext {
                    cache: None,
                    bypass: true,
                    stats: &mut stats,
                    max_workers: 1,
                    working_memory_bytes: 256 << 20,
                },
            });
        // Rebind every retained artifact to the new graph/configuration in the
        // same transaction. No live source read or extraction is needed.
        let changes: Vec<_> = snapshot
            .artifacts
            .into_values()
            .map(|artifact| ArtifactChange::Upsert(Box::new(CapturedInput::new(artifact))))
            .collect();
        let result = CurrentUpdater {
            store: &self.store,
            quota: &quota,
            scope: &scope,
            writer: &writer,
            reservation: &reservation,
            configuration: Some(&configuration),
        }
        .apply_with_resources(&changes, semantic, &resources)?;
        Ok(SemanticReplacement {
            revision: Some(super::runtime::revision(result.commit.token)),
            maintenance_error: result.commit.maintenance_error,
        })
    }

    /// Queue every eligible retained extraction without scanning live sources or
    /// discarding readable vectors. Subsequent service turns replace bounded batches.
    pub fn begin_service_vector_regeneration(
        &self,
        job: Sha256Digest,
    ) -> Result<SemanticReadiness> {
        ensure!(
            self.is_service_collection(),
            "service project owner required"
        );
        crate::service_execution::checkpoint()?;
        let scope = self.current_scope()?.context("workspace is not indexed")?;
        let quota = self.collection_quota()?;
        super::recover_current(&self.store, &quota, &scope)?;
        let writer = self.store.lock()?;
        let read = self.store.current_build_read(&scope, &writer)?;
        if let Some(work) = read_work(&read, &self.store)?
            && work.regeneration_job == Some(job)
            && (work.recompute_boundary.is_some() || work.pending.is_empty())
        {
            return Ok(work.readiness(read_policy(&read, &self.store)?));
        }
        let state = read
            .collection_state()?
            .context("current configuration missing")?;
        let configuration = state.configuration;
        let model = configuration
            .model
            .context("vector regeneration requires an indexed model")?;
        ensure!(
            self.vectors_enabled()?,
            "vectors are disabled for this project"
        );
        let plain = self.store.plain_read()?;
        let (_, vector_generation, committed_rows) = plain
            .reader()
            .vector_setup()?
            .context("vector regeneration requires configured vectors")?;
        drop(plain);
        let mut pending = Vec::new();
        let mut bytes = 0usize;
        let mut after = None;
        loop {
            crate::service_execution::checkpoint()?;
            let page = read.lookup_paths(
                airk_store::current::postings::Lookup::Files,
                "",
                after.as_deref(),
                256,
            )?;
            for path in page.paths {
                let artifact = read.artifact(&path)?.context("current artifact missing")?;
                let retained = artifact
                    .retained
                    .as_ref()
                    .context("retained extraction missing")?;
                let profile = retained
                    .profile
                    .as_ref()
                    .context("retained profile missing")?;
                if !configuration
                    .vector_selection
                    .decision(&path, profile, &artifact.language)?
                    .eligible
                {
                    continue;
                }
                let item = PendingArtifact {
                    path,
                    source_hash: artifact.content_hash.parse()?,
                    extraction_object: retained.object.parse()?,
                };
                bytes = bytes
                    .checked_add(serde_json::to_vec(&item)?.len())
                    .context("semantic manifest overflow")?;
                ensure!(
                    pending.len() < MAX_PENDING_INPUTS && bytes <= 64 << 20,
                    "semantic regeneration admission exceeded"
                );
                pending.push(item);
            }
            after = page.next_after;
            if after.is_none() {
                break;
            }
        }
        pending.sort_unstable_by(|left, right| left.path.cmp(&right.path));
        let now = now_unix_ms()?;
        let work = SemanticWork {
            version: 1,
            selection_digest: configuration.vector_selection.digest()?,
            pipeline_digest: model.pipeline_digest,
            selected_artifacts: pending.len() as u64,
            completed_artifacts: 0,
            selected_units: None,
            completed_units: 0,
            all_units_countable: true,
            force_recompute: true,
            first_ready_unix_ms: now,
            fully_ready_unix_ms: pending.is_empty().then_some(now),
            pending,
            failure: None,
            regeneration_job: Some(job),
            recompute_boundary: Some(RecomputeBoundary::plain(vector_generation, committed_rows)),
        };
        let policy = read_policy(&read, &self.store)?;
        drop(read);
        let reservation = self.publication_reservation()?;
        CurrentUpdater {
            store: &self.store,
            quota: &quota,
            scope: &scope,
            writer: &writer,
            reservation: &reservation,
            configuration: None,
        }
        .apply_with_resources(
            &[],
            None,
            &[work.resource_change(&self.store, &writer, &reservation)?],
        )?;
        Ok(work.readiness(policy))
    }

    pub fn set_default_semantic_search_policy(
        &self,
        policy: DefaultSearchPolicy,
    ) -> Result<SemanticReadiness> {
        let scope = self.current_scope()?.context("workspace is not indexed")?;
        super::recover_current(&self.store, &self.collection_quota()?, &scope)
            .context("recover current before semantic enrichment")?;
        let writer = self.store.lock()?;
        let read = self.store.current_read(&scope)?;
        if read_policy(&read, &self.store)? == policy {
            return readiness(&read, &self.store);
        }
        drop(read);
        let quota = self.collection_quota()?;
        let reservation = self.publication_reservation()?;
        let bytes = serde_json::to_vec(&SavedSearchPolicy { version: 1, policy })?;
        let reference = self
            .store
            .retain_current_resource_owned(&writer, &bytes, &reservation)?;
        CurrentUpdater {
            store: &self.store,
            quota: &quota,
            scope: &scope,
            writer: &writer,
            reservation: &reservation,
            configuration: None,
        }
        .apply_with_resources(
            &[],
            None,
            &[ResourceChange {
                key: POLICY_KEY.into(),
                reference: Some(reference),
            }],
        )?;
        drop(writer);
        let read = self.store.current_read(&scope)?;
        readiness(&read, &self.store)
    }

    fn record_semantic_failure(&self, error: &anyhow::Error) -> Result<()> {
        let scope = self.current_scope()?.context("workspace is not indexed")?;
        let writer = self.store.lock()?;
        let read = self.store.current_read(&scope)?;
        let Some(mut work) = read_work(&read, &self.store)? else {
            return Ok(());
        };
        if work.pending.is_empty() {
            return Ok(());
        }
        work.failure = Some(format!("{error:#}").chars().take(1024).collect());
        drop(read);
        let quota = self.collection_quota()?;
        let reservation = self.publication_reservation()?;
        CurrentUpdater {
            store: &self.store,
            quota: &quota,
            scope: &scope,
            writer: &writer,
            reservation: &reservation,
            configuration: None,
        }
        .apply_with_resources(
            &[],
            None,
            &[work.resource_change(&self.store, &writer, &reservation)?],
        )?;
        Ok(())
    }

    fn semantic_failure(&self, error: anyhow::Error) -> anyhow::Error {
        if error.is::<airk_store::index::VectorGenerationRefused>() {
            // Keep a generation that failed custody checks and its publication untouched.
            return error;
        }
        if error.is::<StaleVectorRegeneration>() || Self::service_enrichment_contention(&error) {
            // A reader may release its gate before this handler runs. Temporary
            // publication exclusion must not become durable semantic failure.
            return error;
        }
        match self.record_semantic_failure(&error) {
            Ok(()) => error,
            // Preserve the original typed cause. In particular, a secondary
            // busy gate must not make corruption or permission errors retryable.
            Err(record) => error.context(format!(
                "record failed semantic enrichment also failed: {record:#}"
            )),
        }
    }

    pub(super) fn drain_with_failure_record(
        &self,
        model: &EmbeddingModel,
        selection: &VectorSelectionPolicy,
        stats: &mut EmbeddingCacheStats,
        max_batches: usize,
        current_work: Option<&mut airk_ingest::CurrentIndexWork>,
        admission: DrainAdmission<'_>,
    ) -> Result<DrainOutcome> {
        let _stage = airk_core::stage_timing::scope("index.drain");
        match self.drain_current_enrichment(
            model,
            selection,
            stats,
            max_batches,
            current_work,
            admission,
        ) {
            Ok(result) => Ok(result),
            Err(error) => Err(self.semantic_failure(error)),
        }
    }

    /// Resume retained semantic inputs without reading live workspace files.
    /// Each batch publishes its vectors and reduced pending set in one transaction.
    pub fn resume_current_enrichment(&self) -> Result<EnrichmentResumeOutcome> {
        self.source_policy_for_work()?;
        crate::service_execution::checkpoint()?;
        let scope = self.current_scope()?.context("workspace is not indexed")?;
        super::recover_current(&self.store, &self.collection_quota()?, &scope)
            .context("recover current before semantic enrichment")?;
        let read = self.store.current_read(&scope)?;
        let Some(work) = read_work(&read, &self.store)? else {
            return Ok(EnrichmentResumeOutcome::observed(None));
        };
        if work.pending.is_empty()
            && (work.regeneration_job.is_none() || read.pending_vector_count()? == 0)
        {
            return Ok(EnrichmentResumeOutcome::observed(Some(
                read.head().sequence,
            )));
        }
        if self.service_collection.is_some() && crate::service_execution::source_yield_requested() {
            // Yielding skips execution admission, not its existing storage/grant fence.
            crate::service_execution::plan(&self.data_root)?;
            return Ok(EnrichmentResumeOutcome::observed(Some(
                read.head().sequence,
            )));
        }
        let execution = match crate::execution::acquire(&self.data_root) {
            Ok(execution) => execution,
            Err(error) => {
                drop(read);
                return Err(self.semantic_failure(error));
            }
        };
        let configuration = read
            .collection_state()?
            .context("current configuration missing")?
            .configuration;
        let objects = configuration
            .model
            .as_ref()
            .context("pending semantic model missing")?;
        ensure!(
            work.pipeline_digest == objects.pipeline_digest
                && work.selection_digest == configuration.vector_selection.digest()?,
            "pending semantic work differs from current configuration"
        );
        let model = match self.open_configured_model(objects) {
            Ok(model) => model,
            Err(error) => {
                drop(read);
                return Err(self.semantic_failure(error));
            }
        };
        drop(read);
        self.drain_with_failure_record(
            &model,
            &configuration.vector_selection,
            &mut EmbeddingCacheStats::default(),
            usize::MAX,
            None,
            DrainAdmission {
                execution: &execution,
                deadline: None,
                expected_publication: None,
            },
        )
        .map(|result| EnrichmentResumeOutcome {
            generation: result.generation,
            maintenance_error: result.maintenance_error,
        })
    }

    #[cfg(test)]
    pub(crate) fn resume_current_enrichment_batches(
        &self,
        max_batches: usize,
    ) -> Result<Option<u64>> {
        self.resume_current_enrichment_batches_bounded(max_batches, None)
            .map(|(generation, _)| generation)
    }

    pub(crate) fn resume_current_enrichment_batches_bounded(
        &self,
        max_batches: usize,
        budget: Option<std::time::Duration>,
    ) -> Result<(Option<u64>, airk_ingest::IndexReport)> {
        self.source_policy_for_work()?;
        ensure!(
            max_batches > 0 && max_batches <= 8,
            "semantic batch limit exceeded"
        );
        crate::service_execution::checkpoint()?;
        let started = std::time::Instant::now();
        let scope = self.current_scope()?.context("workspace is not indexed")?;
        super::recover_current(&self.store, &self.collection_quota()?, &scope)?;
        let read = self.store.current_read(&scope)?;
        let Some(work) = read_work(&read, &self.store)? else {
            let report = self.semantic_report(&read, &EmbeddingCacheStats::default(), started)?;
            return Ok((None, report));
        };
        if work.pending.is_empty()
            && (work.regeneration_job.is_none() || read.pending_vector_count()? == 0)
        {
            let report = self.semantic_report(&read, &EmbeddingCacheStats::default(), started)?;
            return Ok((Some(read.head().sequence), report));
        }
        if self.service_collection.is_some() && crate::service_execution::source_yield_requested() {
            crate::service_execution::plan(&self.data_root)?;
            let mut report =
                self.semantic_report(&read, &EmbeddingCacheStats::default(), started)?;
            report.yield_to_source = true;
            report.current = Some(airk_ingest::CurrentIndexWork::default());
            return Ok((Some(read.head().sequence), report));
        }
        let execution = match crate::execution::acquire(&self.data_root) {
            Ok(execution) => execution,
            Err(error) => {
                drop(read);
                return Err(self.semantic_failure(error));
            }
        };
        let configuration = read
            .collection_state()?
            .context("current configuration missing")?
            .configuration;
        let objects = configuration
            .model
            .as_ref()
            .context("pending semantic model missing")?;
        let model_started = std::time::Instant::now();
        let model = match self.open_configured_model(objects) {
            Ok(model) => model,
            Err(error) => {
                drop(read);
                return Err(self.semantic_failure(error));
            }
        };
        let mut stats = EmbeddingCacheStats {
            model_load_us: u64::try_from(model_started.elapsed().as_micros()).unwrap_or(u64::MAX),
            ..Default::default()
        };
        drop(read);
        let mut current_work = airk_ingest::CurrentIndexWork::default();
        let result = self
            .drain_current_enrichment(
                &model,
                &configuration.vector_selection,
                &mut stats,
                max_batches,
                Some(&mut current_work),
                DrainAdmission {
                    execution: &execution,
                    deadline: budget.map(|duration| started + duration),
                    expected_publication: None,
                },
            )
            .map_err(|error| self.semantic_failure(error))?;
        let mut report = airk_ingest::IndexReport {
            collection: self.collection.clone(),
            publish_us: u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
            ..Default::default()
        };
        result
            .publication
            .context("semantic drain publication missing")?
            .report(&mut report, started);
        super::indexing::record_embedding_stats(&mut report, &stats);
        report.yield_to_source = result.yield_to_source
            || (self.service_collection.is_none()
                && airk_store::scheduler::Queue::new(&self.data_root)
                    .status(&self.collection, &self.root_id())?
                    .is_some_and(|job| {
                        job.requested_revision > job.completed_revision
                            && !job.blocked
                            && (!job.paused || job.manual)
                    }));
        report.current = Some(current_work);
        report.maintenance_error = result.maintenance_error;
        Ok((result.generation, report))
    }

    fn semantic_report(
        &self,
        read: &CurrentRead,
        stats: &EmbeddingCacheStats,
        started: std::time::Instant,
    ) -> Result<airk_ingest::IndexReport> {
        let elapsed = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let semantic = readiness(read, &self.store)?;
        let mut report = airk_ingest::IndexReport {
            collection: self.collection.clone(),
            generation: read.head().sequence,
            indexed_vectors: Some(read.head().graph_head.live_nodes),
            fully_ready_us: (semantic.state == SemanticState::Ready).then_some(elapsed),
            semantic_readiness: Some(semantic),
            publish_us: elapsed,
            ..Default::default()
        };
        report.discovery_readiness = Some(super::progress::readiness(read, &self.store)?);
        if let Some(state) = read.collection_state()? {
            report.vector_eligible_artifacts = state.counts.vector_eligible;
            report.vector_excluded_artifacts = state.counts.vector_excluded;
        }
        super::indexing::record_embedding_stats(&mut report, stats);
        Ok(report)
    }

    /// Publish canonical semantic units from retained extractions under the
    /// same collection lock as the source and policy writers.
    pub(super) fn drain_current_enrichment(
        &self,
        model: &EmbeddingModel,
        selection: &VectorSelectionPolicy,
        stats: &mut EmbeddingCacheStats,
        max_batches: usize,
        mut current_work: Option<&mut airk_ingest::CurrentIndexWork>,
        admission: DrainAdmission<'_>,
    ) -> Result<DrainOutcome> {
        use airk_store::index::{VectorBatch, VectorSetup};
        let scope = self.current_scope()?.context("workspace is not indexed")?;
        let lock = self.store.lock()?;
        if let Some(expected) = admission.expected_publication
            && self.store.plain_read()?.token() != expected
        {
            return Ok(DrainOutcome {
                generation: None,
                publication: None,
                maintenance_error: None,
                yield_to_source: false,
            });
        }
        let quota = self.collection_quota()?;
        let mut writer = self.store.plain_writer(&lock)?;
        let descriptor = model.cache_descriptor()?;
        let setup = VectorSetup {
            dimensions: u32::try_from(model.dimensions())?,
            pipeline: descriptor.identity()?,
        };
        let selection_digest = selection.digest()?;
        let mut generation = None;
        let mut yield_to_source = false;
        let mut reclaim_at_boundary = false;
        for batch in 0..max_batches {
            if (batch > 0 || crate::service_execution::pause_released())
                && self.service_collection.is_some()
                && crate::service_execution::paused_at_boundary()
            {
                crate::service_execution::release_pause_wait();
                reclaim_at_boundary = false;
                break;
            }
            crate::service_execution::checkpoint()?;
            if self.service_collection.is_some()
                && crate::service_execution::source_yield_requested()
            {
                yield_to_source = true;
                reclaim_at_boundary = false;
                break;
            }
            if batch > 0
                && admission
                    .deadline
                    .is_some_and(|end| std::time::Instant::now() >= end)
            {
                break;
            }
            let job = if self.service_collection.is_some() {
                None
            } else {
                airk_store::scheduler::Queue::new(&self.data_root)
                    .status(&self.collection, &self.root_id())?
            };
            if max_batches <= 8
                && job.as_ref().is_some_and(|job| {
                    job.paused || job.blocked || job.requested_revision > job.completed_revision
                })
            {
                reclaim_at_boundary = false;
                break;
            }
            let read = self.store.plain_read()?;
            ensure!(read.scope() == &scope, "semantic index scope changed");
            let Some(mut work) = read_plain_work(&read)? else {
                break;
            };
            generation = Some(read.sequence());
            let state = read
                .collection_state()?
                .context("current configuration missing")?;
            if work.pending.is_empty() {
                let Some(ordinary) = ordinary_work_after_repair(&read, work, &state)? else {
                    break;
                };
                work = ordinary;
            }
            let configuration_matches = work.pipeline_digest == setup.pipeline
                && work.selection_digest == selection_digest
                && state
                    .configuration
                    .model
                    .as_ref()
                    .map(|model| model.pipeline_digest)
                    == Some(setup.pipeline)
                && state.configuration.vector_selection.digest()? == selection_digest
                && read
                    .reader()
                    .vector_setup()?
                    .is_some_and(|(configured, _, _)| configured == setup);
            if !configuration_matches && work.regeneration_job.is_some() {
                return Err(StaleVectorRegeneration.into());
            }
            ensure!(
                configuration_matches,
                "pending semantic work differs from current configuration"
            );
            let regeneration = work
                .regeneration_job
                .map(|job| -> Result<_> {
                    let (_, generation, rows) = read
                        .reader()
                        .vector_setup()?
                        .ok_or(StaleVectorRegeneration)?;
                    let boundary = work.regeneration_boundary(generation, rows)?;
                    Ok((job, generation, boundary.first_id))
                })
                .transpose()?;
            let recent: std::collections::BTreeSet<_> = job
                .iter()
                .flat_map(|job| &job.recent_paths)
                .map(String::as_str)
                .collect();
            let mut selected: Vec<_> = work
                .pending
                .iter()
                .map(|pending| {
                    (
                        !recent.contains(pending.path.as_str()),
                        airk_ingest::priority::agent_path_priority(&pending.path),
                        pending,
                    )
                })
                .collect();
            let priority = |left: &(bool, u8, &PendingArtifact),
                            right: &(bool, u8, &PendingArtifact)| {
                (left.0, &left.1, &left.2.path).cmp(&(right.0, &right.1, &right.2.path))
            };
            if selected.len() > 32 {
                selected.select_nth_unstable_by(32, priority);
                selected.truncate(32);
            }
            selected.sort_unstable_by(priority);
            let before_units = stats.vector_units;
            let mut cache = EmbeddingCacheContext {
                cache: None,
                bypass: regeneration.is_some(),
                stats,
                max_workers: admission.execution.plan.inference_workers,
                working_memory_bytes: admission.execution.plan.working_memory_bytes,
            };
            if admission.expected_publication.is_some() {
                // An inline rebuild keeps its source job's progress accounting.
                crate::service_execution::progress_phase(
                    airk_core::service_progress::WorkPhase::Preparing,
                );
            } else {
                crate::service_execution::progress_waiting(None);
                crate::service_execution::progress_indexed(&airk_core::readiness::IndexProgress {
                    phase: "enrichment_started",
                    ..Default::default()
                });
            }
            let PreparedPlainVectors { mut files, vectors } = prepare_plain_vectors(
                &read,
                &writer,
                model,
                &descriptor,
                selected.into_iter().map(|(_, _, item)| item),
                regeneration.map(|(_, _, first)| (&work, first)),
                &mut cache,
            )?;
            files.sort_unstable_by(|left, right| left.path.cmp(&right.path));
            let published: std::collections::BTreeSet<_> =
                files.iter().map(|file| file.path.as_str()).collect();
            work.pending
                .retain(|pending| !published.contains(pending.path.as_str()));
            work.completed_artifacts += files.len() as u64;
            work.completed_units = work
                .completed_units
                .checked_add(stats.vector_units - before_units)
                .context("semantic unit count overflow")?;
            work.failure = deferred_failure(&work);
            if work.pending.is_empty() {
                if work.all_units_countable {
                    work.selected_units = Some(work.completed_units);
                }
                work.fully_ready_unix_ms = Some(now_unix_ms()?);
                if let Some((_, _, first)) = regeneration {
                    let mut eligible = std::collections::BTreeSet::new();
                    read.visit_paths(&mut |path| {
                        let artifact = read
                            .input(path)?
                            .context("listed index file missing")?
                            .artifact;
                        let profile = artifact
                            .retained
                            .as_ref()
                            .and_then(|retained| retained.profile.as_ref())
                            .context("retained profile missing")?;
                        if selection
                            .decision(path, profile, &artifact.language)?
                            .eligible
                        {
                            eligible.insert(path.to_owned());
                        }
                        Ok(())
                    })?;
                    let deferred = writer.unreplaced_vector_rows(first, &eligible, &vectors)?;
                    if deferred > 0 {
                        work.failure = Some(incomplete_regeneration_message(deferred));
                    }
                }
            }
            let reservation = self.publication_reservation()?;
            let updater = CurrentUpdater {
                store: &self.store,
                quota: &quota,
                scope: &scope,
                writer: &lock,
                reservation: &reservation,
                configuration: None,
            };
            let next = read
                .sequence()
                .checked_add(1)
                .context("semantic publication sequence overflow")?;
            let resources = updater.plain_resources(
                &read,
                &[work.resource_change(&self.store, &lock, &reservation)?],
                &[],
                next,
            )?;
            let publication = read.token();
            drop(read);
            crate::service_execution::progress_phase(
                airk_core::service_progress::WorkPhase::Publishing,
            );
            let vectors = VectorBatch {
                setup: setup.clone(),
                files,
                vectors,
            };
            let committed = match regeneration {
                Some((job, generation, _)) => {
                    writer.commit_regeneration(vectors, resources, publication, job, generation)?
                }
                None => writer.commit_vectors(vectors, resources)?,
            };
            // Settlement can enter a quota checkpoint. Complete it before
            // observers can pause an already committed batch.
            {
                let _settlement = crate::service_execution::pause_turn();
                crate::service_execution::release_pause_wait();
                drop(reservation);
            }
            stats.vector_graph_nodes += committed.rows_added;
            if let Some(current) = current_work.as_deref_mut() {
                current.graph_records += committed.rows_added;
            }
            generation = Some(committed.sequence);
            reclaim_at_boundary = true;
            self.emit_progress(airk_core::readiness::IndexProgress {
                collection: String::new(),
                phase: "enrichment_committed",
                revision: Some(
                    super::runtime::revision(airk_store::current::plain_writer::plain_token(
                        &scope,
                        committed.sequence,
                    ))
                    .to_string(),
                ),
                processed_artifacts: 0,
                committed_artifacts: 0,
                selected_artifacts: Some(work.selected_artifacts),
                total_artifacts: None,
                completed_artifacts: Some(work.completed_artifacts),
                completed_units: Some(work.completed_units),
            });
        }
        drop(writer);
        let maintenance_error = if reclaim_at_boundary {
            self.store
                .reclaim_current_objects(&lock, &scope)
                .err()
                .map(crate::diagnostics::index_maintenance_error)
        } else {
            None
        };
        let publication = PublicationReadiness::read(&self.store.plain_read()?, &self.store)?;
        Ok(DrainOutcome {
            generation: generation.map(|_| publication.token.sequence),
            publication: Some(publication),
            maintenance_error,
            yield_to_source,
        })
    }
}

struct PreparedPlainVectors {
    files: Vec<airk_store::index::FileVectors>,
    vectors: Vec<(Sha256Digest, Vec<f32>)>,
}

fn prepare_plain_vectors<'a>(
    read: &PlainRead,
    writer: &airk_store::current::plain_writer::PlainWriter,
    model: &EmbeddingModel,
    descriptor: &airk_core::embedding::EmbeddingDescriptor,
    selected: impl Iterator<Item = &'a PendingArtifact>,
    regeneration: Option<(&SemanticWork, u64)>,
    cache: &mut EmbeddingCacheContext<'_>,
) -> Result<PreparedPlainVectors> {
    use airk_store::index::{FileVectors, UnitEntry};
    let mut queued = BTreeMap::new();
    let mut embedded = BTreeMap::new();
    let mut existing = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    let mut planned_bytes = 0u64;
    for item in selected {
        let input = read.input(&item.path)?;
        let valid =
            input.as_ref().is_some_and(|input| {
                input.artifact.content_hash == item.source_hash.to_string()
                    && input.artifact.retained.as_ref().is_some_and(|retained| {
                        retained.object == item.extraction_object.to_string()
                    })
            });
        if !valid && regeneration.is_some() {
            return Err(StaleVectorRegeneration.into());
        }
        ensure!(valid, "pending semantic input binding expired");
        let artifact = input.context("pending semantic artifact missing")?.artifact;
        let captured = read.captured(&artifact)?;
        let mut units = Vec::new();
        let planned =
            airk_retrieval::vector_units::visit_vector_units(&captured.payload, model, |unit| {
                let key = airk_core::embedding::embedding_key(descriptor, unit.input.as_bytes())?;
                let members = serde_json::to_vec(&unit.members)?;
                planned_bytes = planned_bytes
                    .saturating_add(members.len() as u64 + 4 * model.dimensions() as u64 + 128);
                ensure!(
                    planned_bytes <= (cache.working_memory_bytes / 4) as u64,
                    "semantic vector batch exceeds working memory allowance"
                );
                if !existing.contains(&key)
                    && !embedded.contains_key(&key)
                    && !queued.contains_key(&key)
                {
                    let row = writer.vector_row(&key)?;
                    let reuse = match (row, regeneration) {
                        (Some(row), Some((work, first))) if row < first => {
                            !writer.regeneration_key_is_covered(&key, work)?
                        }
                        (Some(_), _) => true,
                        (None, _) => false,
                    };
                    if reuse {
                        existing.insert(key);
                    } else {
                        queued.insert(key, unit.input);
                    }
                }
                units.push(UnitEntry {
                    ordinal: u32::try_from(units.len())?,
                    embedding_key: key,
                    members,
                });
                crate::service_execution::progress_semantic_prepared();
                if queued.len() == airk_retrieval::embedding_batch::MAX_BATCH_CHUNKS {
                    embed_plain_inputs(model, cache, &mut queued, &mut embedded)?;
                }
                Ok(())
            })?;
        cache.stats.vector_units += planned.units;
        cache.stats.vector_body_bytes += planned.body_bytes;
        cache.stats.vector_planning_us += planned.planning_us;
        files.push(FileVectors {
            path: item.path.clone(),
            source_hash: item.source_hash,
            units,
            failed: false,
        });
    }
    embed_plain_inputs(model, cache, &mut queued, &mut embedded)?;
    if regeneration.is_some() {
        for (key, vector) in &embedded {
            ensure!(
                vector.is_some() || writer.vector_row(key)?.is_none(),
                "vector regeneration did not produce a replacement for a ready input"
            );
        }
    }
    let mut served_units = 0;
    for file in &mut files {
        file.units.retain(|unit| {
            existing.contains(&unit.embedding_key)
                || embedded
                    .get(&unit.embedding_key)
                    .is_some_and(Option::is_some)
        });
        served_units += file.units.len();
    }
    let vectors: Vec<_> = embedded
        .into_iter()
        .filter_map(|(key, vector)| vector.map(|vector| (key, vector)))
        .collect();
    let reused = served_units
        .checked_sub(vectors.len())
        .context("more new vector rows than served semantic inputs")?;
    cache.stats.vector_reused_inputs += u64::try_from(reused)?;
    Ok(PreparedPlainVectors { files, vectors })
}

fn embed_plain_inputs(
    model: &EmbeddingModel,
    cache: &mut EmbeddingCacheContext<'_>,
    queued: &mut BTreeMap<Sha256Digest, String>,
    embedded: &mut BTreeMap<Sha256Digest, Option<Vec<f32>>>,
) -> Result<()> {
    if queued.is_empty() {
        return Ok(());
    }
    let batch = std::mem::take(queued);
    let texts = batch.values().map(String::as_str).collect::<Vec<_>>();
    let vectors = model.embed_batch(&texts, cache)?;
    ensure!(
        vectors.len() == batch.len(),
        "embedding batch returned the wrong number of vectors"
    );
    embedded.extend(batch.into_keys().zip(vectors));
    Ok(())
}

#[cfg(test)]
mod tests;

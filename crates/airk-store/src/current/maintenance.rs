// SPDX-License-Identifier: Apache-2.0
//! Complete ownership proof before bounded current-object reclamation.
use super::{
    CurrentRead, CurrentScope, CurrentToken, CurrentWriter, TransactionPhase,
    gate::{CurrentGateContention, Gate},
    map::MapDomain,
    metadata::FileMetadataRef,
    postings::Lookup,
};
use crate::{FileStore, WriterLock};
use airk_core::{identity::Sha256Digest, model_objects::ModelObjectSet};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

const DELETE_BATCH: usize = 4096;
const MODEL_DIRECTORY: &str = "objects/models";
const LEGACY_OBJECT_DIRECTORIES: &[&str] = &[
    "objects/artifacts",
    "objects/sources",
    MODEL_DIRECTORY,
    "objects/embedding-packs",
    "current-metadata",
    "current-resources",
];

fn local_model(model: Option<&ModelObjectSet>) -> Option<&ModelObjectSet> {
    model.filter(|model| model.shared.is_none())
}

fn retained_models(model: Option<&ModelObjectSet>) -> impl Iterator<Item = PathBuf> + '_ {
    local_model(model).into_iter().flat_map(|model| {
        model
            .assets
            .values()
            .map(|asset| PathBuf::from(MODEL_DIRECTORY).join(asset.sha256.to_string()))
    })
}

pub struct ReclamationPlan {
    token: CurrentToken,
    collection: PathBuf,
    retained: BTreeSet<PathBuf>,
    projection_manifest_references: u64,
    projection_leaf_references: u64,
    projection_encoded_bytes: u64,
}
impl ReclamationPlan {
    /// Logical reference/object-byte counts, not physical I/O or unique allocations.
    pub fn projection_counts(&self) -> (u64, u64, u64) {
        (
            self.projection_manifest_references,
            self.projection_leaf_references,
            self.projection_encoded_bytes,
        )
    }
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct ReclamationReport {
    pub removed_files: usize,
    pub removed_bytes: u64,
    pub pending: bool,
}

impl CurrentRead {
    pub fn reclamation_plan(&self, store: &FileStore) -> Result<ReclamationPlan> {
        let state = self
            .collection_state()?
            .context("current reclamation requires collection metadata")?;
        let page = self.lookup_paths(Lookup::Files, "", None, 100_000)?;
        ensure!(
            page.next_after.is_none() && page.paths.len() as u64 == state.counts.files,
            "current reclamation inventory exceeds complete proof budget"
        );
        let mut retained = BTreeSet::new();
        let mut metadata_bytes = 0usize;
        let mut projection_manifest_references = 0u64;
        let mut projection_leaf_references = 0u64;
        let mut projection_encoded_bytes = 0u64;
        for path in page.paths {
            let artifact = self
                .artifact(&path)?
                .context("current reclamation artifact missing")?;
            let reference = artifact
                .retained
                .as_ref()
                .context("current reclamation extraction missing")?;
            reference.object.parse::<Sha256Digest>()?;
            artifact.content_hash.parse::<Sha256Digest>()?;
            let payload = reference
                .payload_encoding
                .as_ref()
                .map_or(reference.object.as_str(), |r| r.stored_digest.as_str());
            payload.parse::<Sha256Digest>()?;
            retained.insert(PathBuf::from("objects/artifacts").join(payload));
            if reference.raw_source {
                let source = reference
                    .source_encoding
                    .as_ref()
                    .map_or(artifact.content_hash.as_str(), |r| r.stored_digest.as_str());
                source.parse::<Sha256Digest>()?;
                retained.insert(PathBuf::from("objects/sources").join(source));
            }
            if let Some(bytes) = self.map_get(MapDomain::FileMetadata, path.as_bytes())? {
                let reference: FileMetadataRef = serde_json::from_slice(&bytes)?;
                ensure!(
                    reference.path == path,
                    "current reclamation metadata binding mismatch"
                );
                metadata_bytes = metadata_bytes
                    .checked_add(reference.bytes)
                    .context("current reclamation metadata overflow")?;
                ensure!(
                    metadata_bytes <= super::MAX_CURRENT_METADATA_READ_BYTES,
                    "current reclamation metadata budget exceeded"
                );
                let file = store.read_current_metadata(&reference)?;
                super::metadata::verify(&artifact, &file, self.head().sequence)?;
                if let Some(native) = &reference.native_facts {
                    metadata_bytes = metadata_bytes
                        .checked_add(native.bytes)
                        .context("projection retention metadata overflow")?;
                    ensure!(
                        metadata_bytes <= super::MAX_CURRENT_METADATA_READ_BYTES,
                        "current reclamation metadata budget exceeded"
                    );
                    let projection = self
                        .native_fact_projection(store, &path)?
                        .context("native retention projection missing")?;
                    let counts = projection.stats();
                    projection.retain_paths(&mut retained)?;
                    projection_manifest_references = projection_manifest_references
                        .checked_add(1)
                        .context("projection retention count overflow")?;
                    projection_leaf_references = projection_leaf_references
                        .checked_add(counts.leaf_objects as u64)
                        .context("projection retention count overflow")?;
                    projection_encoded_bytes = projection_encoded_bytes
                        .checked_add(counts.leaf_encoded_bytes)
                        .and_then(|bytes| bytes.checked_add(counts.manifest_encoded_bytes as u64))
                        .context("projection retention byte overflow")?;
                }

                if let Some(text) = &reference.text_ranges {
                    metadata_bytes = metadata_bytes
                        .checked_add(text.root.bytes)
                        .context("text retention metadata overflow")?;
                    ensure!(
                        metadata_bytes <= super::MAX_CURRENT_METADATA_READ_BYTES,
                        "text retention metadata budget exceeded"
                    );
                    store.retain_text_range_paths(text, &artifact, &mut retained)?;
                }
                if let Some(lines) = &reference.native_lines {
                    ensure!(
                        lines.bytes <= super::native_range::MAX_LINE_INDEX_BYTES,
                        "line retention metadata exceeds bound"
                    );
                    retained.insert(
                        PathBuf::from("current-resources")
                            .join(format!("{}.json", lines.object_digest()?)),
                    );
                }
                if let Some(edges) = &reference.native_edges {
                    store.retain_projection_paths(edges, &mut retained)?;
                }
                retained.insert(PathBuf::from("current-metadata").join(format!(
                        "{}.json",
                        reference
                            .encoding
                            .as_ref()
                            .map_or(reference.digest.to_string(), |e| e.stored_digest.clone())
                    )));
            }
        }
        retained.extend(retained_models(state.configuration.model.as_ref()));
        for key in super::resources::KEYS {
            if let Some(reference) = self.resource_reference(key)? {
                retained.insert(
                    PathBuf::from("current-resources")
                        .join(format!("{}.json", reference.object_digest()?)),
                );
                if key == "analysis-projection" {
                    store.retain_projection_paths(&reference, &mut retained)?;
                }
                if key == "embedding-cache" {
                    let manifest = crate::vector_cache::VectorCacheManifest::from_bytes(
                        &store.read_current_resource(&reference)?,
                    )?;
                    for pack in manifest.packs {
                        retained.insert(
                            PathBuf::from("objects/embedding-packs").join(pack.sha256.to_string()),
                        );
                    }
                }
            }
        }
        Ok(ReclamationPlan {
            token: self.token()?,
            collection: store.directory().canonicalize()?,
            retained,
            projection_manifest_references,
            projection_leaf_references,
            projection_encoded_bytes,
        })
    }
}

impl CurrentWriter<'_> {
    pub fn reclaim_objects(&mut self, plan: &ReclamationPlan) -> Result<ReclamationReport> {
        ensure!(
            self.phase()? == TransactionPhase::Ready
                && self.pending()?.is_none()
                && self.head()?.token()? == plan.token,
            "current reclamation proof expired or publication is pending"
        );
        let collection = self.collection_directory();
        ensure!(
            collection.canonicalize()? == plan.collection,
            "foreign current reclamation plan"
        );
        // A current-head proof does not include the writer's next captured
        // batch or its prior reuse inputs. Defer until that owner releases them.
        if self.has_object_captures() {
            return Ok(ReclamationReport {
                pending: true,
                ..Default::default()
            });
        }
        // A WAL snapshot protects SQL pages, not external retained files. The
        // request's shared OS lease survives commits and disconnect; only actual
        // release/process exit permits this exclusion and subsequent deletion.
        if !self.reclaim_exclusive()? {
            return Ok(ReclamationReport {
                pending: true,
                ..Default::default()
            });
        }
        reclaim_candidates(
            collection,
            &plan.collection,
            &plan.retained,
            LEGACY_OBJECT_DIRECTORIES,
            DELETE_BATCH,
        )
    }
}

/// Holds reader exclusion while an existing local model is replaced.
pub struct CurrentModelReplacement<'a> {
    store: &'a FileStore,
    writer: &'a WriterLock,
    scope: &'a CurrentScope,
    _gate: Gate,
}

impl CurrentModelReplacement<'_> {
    /// After a successful publication, collect files outside its model references.
    pub fn reclaim(self) -> Result<ReclamationReport> {
        if self.writer.has_object_captures() {
            return Ok(ReclamationReport {
                pending: true,
                ..Default::default()
            });
        }
        self.store.reclaim_plain_models(self.scope, DELETE_BATCH)
    }
}

impl FileStore {
    /// Refuse replacement of a pinned collection-local model before vector setup.
    pub fn begin_local_model_replacement<'a>(
        &'a self,
        writer: &'a WriterLock,
        scope: &'a CurrentScope,
        next: Option<&ModelObjectSet>,
    ) -> Result<Option<CurrentModelReplacement<'a>>> {
        super::gate::check_writer(self, writer)?;
        let state = self.plain_model_state(scope)?;
        let previous = local_model(state.configuration.model.as_ref());
        if previous.is_none() || previous == local_model(next) {
            return Ok(None);
        }
        Ok(Some(CurrentModelReplacement {
            store: self,
            writer,
            scope,
            _gate: Gate::exclusive(self, writer)?,
        }))
    }

    fn plain_model_state(
        &self,
        scope: &CurrentScope,
    ) -> Result<super::collection::CollectionState> {
        let read = self.plain_read()?;
        ensure!(read.scope() == scope, "foreign model reclamation scope");
        read.collection_state()?
            .context("model reclamation requires collection metadata")
    }

    fn reclaim_plain_models(
        &self,
        scope: &CurrentScope,
        limit: usize,
    ) -> Result<ReclamationReport> {
        let collection = self.directory().canonicalize()?;
        let state = self.plain_model_state(scope)?;
        let retained = retained_models(state.configuration.model.as_ref()).collect();
        reclaim_candidates(
            self.directory(),
            &collection,
            &retained,
            &[MODEL_DIRECTORY],
            limit,
        )
    }

    /// Reap generations retired by a committed configuration change.
    /// A pinned reader defers unlinking until the normal maintenance sweep.
    pub fn reclaim_obsolete_vector_generations(&self, writer: &WriterLock) -> Result<()> {
        let _gate = match Gate::exclusive(self, writer) {
            Err(error) if matches!(error.downcast_ref(), Some(CurrentGateContention::Readers)) => {
                return Ok(());
            }
            result => result?,
        };
        crate::index::IndexWriter::reclaim_obsolete_vector_generations(self.directory())?;
        Ok(())
    }

    /// Reclaim without reserving additional database/WAL capacity. The matching
    /// writer pins the publication, and the exclusive object gate excludes all
    /// readers before any retained file is removed.
    pub fn reclaim_current_objects(
        &self,
        writer: &crate::WriterLock,
        scope: &super::CurrentScope,
    ) -> Result<ReclamationReport> {
        self.reclaim_current_objects_with_limit(writer, scope, DELETE_BATCH)
    }

    pub(crate) fn reclaim_current_objects_with_limit(
        &self,
        writer: &crate::WriterLock,
        scope: &super::CurrentScope,
        limit: usize,
    ) -> Result<ReclamationReport> {
        ensure!(
            limit <= DELETE_BATCH,
            "invalid current reclamation batch limit"
        );
        super::gate::check_writer(self, writer)?;
        if writer.has_object_captures() {
            return Ok(ReclamationReport {
                pending: true,
                ..Default::default()
            });
        }
        if super::plain_writer::is_plain_index(self.directory()) {
            let read = self.plain_read()?;
            ensure!(read.scope() == scope, "foreign plain reclamation scope");
            let vectors = read.reader().vector_sweep_pending()?;
            drop(read);
            let models = self.directory().join(MODEL_DIRECTORY).try_exists()?;
            if !models && !vectors {
                return Ok(ReclamationReport::default());
            }
            let _gate = match Gate::exclusive(self, writer) {
                Err(error)
                    if matches!(error.downcast_ref(), Some(CurrentGateContention::Readers)) =>
                {
                    return Ok(ReclamationReport {
                        pending: true,
                        ..Default::default()
                    });
                }
                result => result?,
            };
            let mut report = if models {
                self.reclaim_plain_models(scope, limit)?
            } else {
                ReclamationReport::default()
            };
            if vectors {
                let retired =
                    crate::index::IndexWriter::reclaim_vector_slots(self.directory(), |peak| {
                        let quota = crate::quota::Quota::for_store(self)?;
                        let owner = self.managed_path()?;
                        let reservation = quota.reserve(owner.collection, peak)?;
                        reservation.charge(peak)?;
                        Ok(reservation)
                    })?;
                report.removed_files += retired.removed_files;
                report.removed_bytes = report.removed_bytes.saturating_add(retired.removed_bytes);
                report.pending |= retired.pending;
            }
            return Ok(report);
        }
        let mut read = self.current_build_read(scope, writer)?;
        if read.has_prepared_update()? {
            return Ok(ReclamationReport {
                pending: true,
                ..Default::default()
            });
        }
        if read.collection_state()?.is_none() {
            return Ok(ReclamationReport::default());
        }
        let plan = read.reclamation_plan(self)?;
        // This snapshot is private to the cleanup operation; no escaped clone
        // can continue reading external files after the gate is upgraded.
        if !std::sync::Arc::get_mut(&mut read)
            .context("shared reclamation snapshot")?
            .reclaim_exclusive()?
        {
            return Ok(ReclamationReport {
                pending: true,
                ..Default::default()
            });
        }
        reclaim_candidates(
            self.directory(),
            &plan.collection,
            &plan.retained,
            LEGACY_OBJECT_DIRECTORIES,
            limit,
        )
    }
}

fn reclaim_candidates(
    collection: &Path,
    canonical_collection: &Path,
    retained: &BTreeSet<PathBuf>,
    directories: &[&str],
    limit: usize,
) -> Result<ReclamationReport> {
    let mut candidates = Vec::new();
    let mut visited = 0usize;
    'directories: for &name in directories {
        let directory = collection.join(name);
        if !directory.try_exists()? {
            continue;
        }
        for ancestor in directory.ancestors().take_while(|p| *p != collection) {
            let metadata = std::fs::symlink_metadata(ancestor)?;
            ensure!(
                metadata.is_dir() && !metadata.file_type().is_symlink(),
                "linked current object directory"
            );
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    metadata.file_attributes() & 0x400 == 0,
                    "redirected current object directory"
                );
            }
        }
        for entry in std::fs::read_dir(&directory)? {
            visited += 1;
            ensure!(
                visited <= 1_000_000,
                "current reclamation unrecognized-entry budget exceeded"
            );
            let entry = entry?;
            let metadata = std::fs::symlink_metadata(entry.path())?;
            ensure!(
                metadata.is_file() && !metadata.file_type().is_symlink(),
                "nonregular current object"
            );
            let file = entry.file_name();
            let file = file.to_str().context("non-UTF-8 current object")?;
            let digest = if name.starts_with("current-") {
                file.strip_suffix(".json").unwrap_or("")
            } else {
                file
            };
            if digest.parse::<Sha256Digest>().is_err() {
                continue;
            }
            let relative = PathBuf::from(name).join(file);
            if !retained.contains(&relative) {
                candidates.push((entry.path(), metadata.len()));
                // One extra candidate proves more work remains. Do not
                // require a million-file garbage inventory before the
                // first bounded deletion pass can free any space.
                if candidates.len() > limit {
                    break 'directories;
                }
            }
        }
    }
    // The complete current-head ownership proof precedes every batch.
    // Validate each candidate before removal; unvisited entries stay intact.
    let mut report = ReclamationReport {
        pending: candidates.len() > limit,
        ..Default::default()
    };
    for (path, bytes) in candidates.into_iter().take(limit) {
        ensure!(
            path.canonicalize()?.starts_with(canonical_collection),
            "current reclamation escaped collection"
        );
        crate::managed_collection::reject_file_aliases(&path, &std::fs::symlink_metadata(&path)?)?;
        std::fs::remove_file(path)?;
        report.removed_files += 1;
        report.removed_bytes = report
            .removed_bytes
            .checked_add(bytes)
            .context("current reclamation byte overflow")?;
    }
    Ok(report)
}

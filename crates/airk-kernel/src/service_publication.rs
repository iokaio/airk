// SPDX-License-Identifier: Apache-2.0
//! Replacement coordination; selection, ownership and bytes stay in store.
use crate::Kernel;
use airk_core::identity::{RevisionToken, Sha256Digest};
use airk_store::service::collection;
use anyhow::{Context, Result, ensure};
use std::sync::Arc;

impl Kernel {
    pub fn pending_service_retirements(&self) -> Result<usize> {
        self.service_collection
            .as_ref()
            .context("service collection required")?
            .pending_retirements()
    }
    pub fn service_recovery_required(&self) -> Result<bool> {
        ensure!(
            self.service_collection.is_some(),
            "service collection required"
        );
        let selected = self.refresh_service_snapshot()?;
        selected.store.require_current_runtime_format()?;
        let Some(scope) = selected.current_scope()? else {
            return Ok(false);
        };
        selected.store.current_read(&scope)?.has_prepared_update()
    }

    pub fn require_service_current_format(&self) -> Result<()> {
        self.refresh_service_snapshot()?
            .store
            .require_current_runtime_format()
    }

    pub fn recover_service_publication(&self) -> Result<Option<RevisionToken>> {
        ensure!(
            self.service_collection.is_some(),
            "service collection required"
        );
        crate::service_execution::checkpoint()?;
        let selected = self.refresh_service_snapshot()?;
        selected.require_current_vector_engine()?;
        selected.recover_runtime_bootstrap()?;
        let Some(scope) = selected.current_scope()? else {
            return Ok(None);
        };
        let recovered = crate::current::recover_current(
            &selected.store,
            &selected.collection_quota()?,
            &scope,
        )?;
        Ok(Some(RevisionToken {
            incarnation: recovered.token.incarnation,
            generation: recovered.token.sequence,
            revision: recovered.token.digest,
        }))
    }
    pub fn maintain_service_collection(&self) -> Result<collection::RetirementReport> {
        let collection = self
            .service_collection
            .as_ref()
            .context("service collection required")?;
        crate::service_execution::checkpoint()?;
        collection.recover_abandoned_replacement()?;
        let mut report = self.retire_service_incarnations()?;
        if report.pending > 0 {
            // Share the same deletion budget with active-object reclamation.
            report.pending_objects = true;
        } else {
            let remaining = 4096u32
                .checked_sub(report.removed_files)
                .context("retirement batch exceeded")?;
            let current = collection.reclaim_current_objects(remaining as usize)?;
            report.removed_files += u32::try_from(current.removed_files)?;
            report.pending_objects = current.pending;
        }
        Ok(report)
    }
    pub fn service_rebuild_receipt(&self) -> Result<Option<collection::RebuildReceipt>> {
        self.service_collection
            .as_ref()
            .map(|collection| collection.last_rebuild_receipt())
            .transpose()
            .map(Option::flatten)
    }
    pub fn retire_service_incarnations(&self) -> Result<collection::RetirementReport> {
        self.service_collection
            .as_ref()
            .context("service collection required")?
            .retire()
    }
    /// One request selects and pins its incarnation atomically with manifest
    /// handoff. Ordinary/legacy kernels remain unchanged; idle kernels pin none.
    pub fn refresh_service_snapshot(&self) -> Result<Self> {
        if self.request_publication.is_some() {
            self.scoped_read_fingerprint()?;
            return Ok(self.clone());
        }
        let Some(collection) = &self.service_collection else {
            return Ok(self.clone());
        };
        let selection = Arc::new(collection.select()?);
        let mut selected = self.clone();
        selected.store = self.inherit_shared_models(selection.store.clone())?;
        selected.service_selection = Some(selection);
        Ok(selected)
    }
    pub fn rebuild_service(&self, job: Sha256Digest) -> Result<RevisionToken> {
        self.source_policy_for_work()?;
        self.require_service_sources()?;
        let collection = self
            .service_collection
            .as_ref()
            .context("replacement rebuilding requires a service project owner")?;
        collection.recover_abandoned_replacement()?;
        let previous = self.refresh_service_snapshot()?;
        let scope = previous.current_scope()?;
        let mut replaces_vector_engine = false;
        let expected = if let Some(scope) = scope.as_ref() {
            match previous
                .store
                .current_read(scope)
                .and_then(|read| read.token())
            {
                Ok(token) => Some(token),
                Err(error) => {
                    if let Some(refusal) =
                        error.downcast_ref::<airk_core::readiness::VectorEngineReindexRequired>()
                    {
                        replaces_vector_engine = true;
                        Some(airk_store::current::CurrentToken {
                            incarnation: refusal.indexed_revision.incarnation,
                            sequence: refusal.indexed_revision.generation,
                            digest: refusal.indexed_revision.revision,
                        })
                    } else {
                        // Preserve the existing rebuild path for an unreadable old index.
                        None
                    }
                }
            }
        } else {
            None
        };
        let mut replacement =
            collection.begin_replacement(crate::service_broker::new_instance_id()?, job)?;
        let mut next = self.clone();
        // The unpublished replacement is not the session's selected request
        // store. Build and qualify it through ordinary strict readers.
        next.native_owner = Arc::new(std::sync::Mutex::new(None));
        next.store = self.inherit_shared_models(replacement.store())?;
        next.service_selection = None;
        next.request_publication = None;
        let settings = collection::copy_settings(
            &previous.store,
            &next.store,
            &self.root_id(),
            &self.collection_quota()?,
        )?;
        next.rebuild_extraction_policy()?;
        next.vector_selection()?;
        next.scan_limits()?;
        next.configured_roots()?;
        // Record actual replacement source work once, even if later verification
        // or manifest handoff fails. Job completion remains a separate receipt.
        next.observe_service_index(airk_core::usage::UsageOperation::Reindex, || {
            next.index_current(true, !replaces_vector_engine)
        })?;
        if replaces_vector_engine && next.vectors_enabled()? {
            let status = next.status()?;
            ensure!(
                status.local_model_ready
                    && (status.semantic_readiness.state
                        == airk_core::readiness::SemanticState::Ready
                        || status.semantic_readiness.selected_artifacts == 0),
                "replacement vectors are incomplete"
            );
        }
        // Bounded pages authenticate retained sources/extractions and identify
        // one exact target revision. No live-source substitution is permitted.
        let mut after = None;
        let mut revision = None;
        loop {
            crate::service_execution::checkpoint()?;
            let report = next.diagnose_current(revision, after.as_deref(), 32, 64 << 20)?;
            ensure!(
                report.failed_objects == 0 && report.skipped_large == 0,
                "replacement retained verification incomplete"
            );
            revision = Some(report.publication.token);
            if report.complete {
                break;
            }
            after = Some(
                report
                    .next_after
                    .context("replacement verification continuation missing")?,
            );
        }
        let coverage = next.coverage(true)?;
        // A deterministic per-file extraction failure (malformed or over-budget
        // input) must not block replacement forever. It stays reported in the
        // refreshed coverage; every other incomplete measurement still refuses.
        ensure!(
            coverage.indexed
                && coverage.scan_complete
                && !coverage.budget_exhausted
                && !coverage.source_configuration_pending
                && coverage.stale == 0
                && coverage.missing == 0
                && coverage.capacity_blocked == 0
                && coverage.unreadable == 0
                && coverage.pending_removals == 0
                && coverage.current.checked_add(coverage.extraction_failed)
                    == Some(coverage.eligible),
            "sources or configuration changed during replacement; keep the current index and reconcile before retrying"
        );
        ensure!(
            collection::settings_digest(&previous.store, &self.root_id())? == settings
                && collection::settings_digest(&next.store, &self.root_id())? == settings,
            "replacement configuration plan expired"
        );
        crate::service_execution::checkpoint()?;
        let token = replacement.commit_from_store(expected, settings, &previous.store)?;
        self.retire_failed_native_owner_after_replacement(
            scope.as_ref().map(|scope| scope.incarnation),
            token,
        )?;
        Ok(RevisionToken {
            incarnation: token.incarnation,
            generation: token.sequence,
            revision: token.digest,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::SearchQuery;
    use std::path::Path;

    #[test]
    fn retained_predecessor_allows_only_explicit_replacement() -> Result<()> {
        use sha2::{Digest, Sha256};
        use std::fs;
        exercise_retained_reindex(airk_core::embedding::WORD_ENGINE_ID, |model| {
            let vocab = br#"{"harbor":[1.0,0.0],"survey":[0.0,1.0]}"#;
            fs::write(model.join("vocabulary.json"), vocab)?;
            fs::write(
                model.join("model.json"),
                serde_json::to_vec(&serde_json::json!({
                    "schema":1,"name":"replacement control","license":"Apache-2.0","dimensions":2,
                    "sha256":format!("{:x}",Sha256::digest(vocab))
                }))?,
            )?;
            Ok(())
        })
    }

    #[cfg(feature = "local-inference")]
    #[test]
    #[ignore = "requires AIRK_TEST_MODEL_DIR with verified MiniLM assets"]
    fn retained_predecessor_explicit_candle_reindex() -> Result<()> {
        let owner = crate::unlinked_tempdir()?;
        let lease = std::sync::Arc::new(airk_store::service::ServiceLease::acquire(owner.path())?);
        crate::inference_owner::run_service_inference(lease, || {
            exercise_retained_reindex(airk_core::embedding::CANDLE_ENGINE_ID, |destination| {
                let model = std::path::PathBuf::from(std::env::var("AIRK_TEST_MODEL_DIR")?);
                let plan = airk_retrieval::model::inspect_object_plan(&model)?;
                for name in plan.assets.keys() {
                    std::fs::copy(
                        model.join(name.filename()),
                        destination.join(name.filename()),
                    )?;
                }
                Ok(())
            })
        })?
    }

    fn exercise_retained_reindex(
        expected_engine: &str,
        install_model: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        use airk_core::readiness::VectorEngineReindexRequired;
        use sha2::{Digest, Sha256};
        use std::fs;
        let owner = crate::unlinked_tempdir()?;
        let source = owner.path().join("source");
        let data = owner.path().join("data");
        fs::create_dir(&source)?;
        let sample = include_bytes!("../../../scripts/vector-engine-fixture/sample.md");
        fs::write(source.join("sample.md"), sample)?;
        let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "local")?;
        kernel.index_service_sources()?;
        assert!(kernel.status()?.vector_identity.is_none());
        assert!(kernel.status_summary()?.get("vector_identity").is_none());
        let scope = kernel.current_scope()?.context("initial publication")?;
        let directory = kernel.store.directory();
        let retained =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vector-engine-predecessor");
        // Rebind only the scope of this disposable copy to the test's real registration.
        // The model reference, vector data, counters and pipeline remain the captured bytes.
        fs::copy(
            retained.join("local.sqlite"),
            directory.join("index.sqlite3"),
        )?;
        fs::copy(retained.join("local.f32"), directory.join("vectors-1.f32"))?;
        let objects = directory.join("objects/models");
        fs::create_dir_all(&objects)?;
        let bytes = fs::read(retained.join("local-manifest.json"))?;
        fs::write(objects.join(format!("{:x}", Sha256::digest(&bytes))), bytes)?;
        let db = rusqlite::Connection::open(directory.join("index.sqlite3"))?;
        assert_eq!(
            db.execute(
                "UPDATE meta SET value=?1 WHERE key='scope'",
                [serde_json::to_vec(&scope)?]
            )?,
            1
        );
        drop(db);
        let previous = kernel
            .status()
            .err()
            .context("previous publication was served")?
            .downcast::<VectorEngineReindexRequired>()?;
        let before = fs::read(directory.join("index.sqlite3"))?;
        let matrix = fs::read(directory.join("vectors-1.f32"))?;
        let project = crate::service_projects::registration(&source, &data, "local")?;
        for _ in 0..2 {
            let reopened = Kernel::open_service_collection_for_diagnostics(
                &source,
                Some(data.clone()),
                "local",
            )?;
            let snapshot = reopened.inspect_service(project.binding)?;
            assert_eq!(snapshot.vector_engine_error.as_ref(), Some(&previous));
            assert_eq!(snapshot.publication, Some(previous.indexed_revision));
            assert_eq!(
                reopened.status_summary()?["index_error"],
                previous.receipt()["error"]
            );
            for error in [
                reopened.search(&query("harbor")).unwrap_err(),
                reopened.semantic_search(&query("harbor")).unwrap_err(),
                reopened.hybrid_search(&query("harbor")).unwrap_err(),
                reopened.index_service_sources().unwrap_err(),
                reopened.recover_service_publication().unwrap_err(),
            ] {
                assert_eq!(
                    error.downcast_ref::<VectorEngineReindexRequired>(),
                    Some(&previous),
                    "{error:#}"
                );
            }
        }
        assert_eq!(fs::read(directory.join("index.sqlite3"))?, before);
        assert_eq!(fs::read(directory.join("vectors-1.f32"))?, matrix);
        // A missing replacement model must keep the refused incarnation selected.
        assert!(
            kernel
                .rebuild_service(Sha256Digest::from_bytes([9; 32]))
                .is_err()
        );
        assert_eq!(
            kernel
                .refresh_service_snapshot()?
                .status()
                .err()
                .context("failed replacement changed selected publication")?
                .downcast_ref::<VectorEngineReindexRequired>(),
            Some(&previous)
        );
        let model = data.join("models/local");
        fs::create_dir_all(&model)?;
        install_model(&model)?;
        let pinned = kernel.refresh_service_snapshot()?;
        let token = kernel.rebuild_service(Sha256Digest::from_bytes([10; 32]))?;
        assert_ne!(token.incarnation, previous.indexed_revision.incarnation);
        let next = kernel.refresh_service_snapshot()?;
        let status = next.status()?;
        assert_eq!(status.publication.unwrap().token, token);
        assert_eq!(
            pinned.status_summary()?["index_error"],
            previous.receipt()["error"]
        );
        let identity = status
            .vector_identity
            .context("replacement vector identity")?;
        assert_eq!(identity.engine_id, expected_engine);
        assert_eq!(
            Some(identity.pipeline_digest),
            status.semantic_readiness.pipeline_digest
        );
        assert_eq!(
            next.status_summary()?["vector_identity"],
            serde_json::to_value(&identity)?
        );
        assert!(status.indexed_vectors > 0);
        assert!(!next.semantic_search(&query("harbor"))?.hits.is_empty());
        assert_eq!(fs::read(source.join("sample.md"))?, sample);
        // Losing the marker on a version-two matrix is corruption.
        let database = rusqlite::Connection::open(next.store.directory().join("index.sqlite3"))?;
        assert_eq!(
            database.execute("DELETE FROM meta WHERE key='vector_engine'", [])?,
            1
        );
        drop(database);
        let corrupt = next.status_summary().unwrap_err();
        assert!(!corrupt.is::<VectorEngineReindexRequired>());
        assert!(
            corrupt.to_string().contains("publication engine marker"),
            "{corrupt:#}"
        );
        Ok(())
    }

    #[test]
    fn service_object_cleanup_releases_its_own_selection_but_respects_other_readers() -> Result<()>
    {
        let root = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        std::fs::write(root.path().join("note.txt"), "retained source")?;
        let kernel =
            Kernel::open_service_collection(root.path(), Some(data.path().into()), "fixture")?;
        kernel.configure_vectors(false)?;
        kernel.index_service_sources()?;
        let selected = kernel.refresh_service_snapshot()?;
        let models = selected.store.directory().join("objects/models");
        std::fs::create_dir_all(&models)?;
        let orphan = models.join("0".repeat(64));
        std::fs::write(&orphan, b"abandoned model capture")?;
        let pinned = kernel.maintain_service_collection()?;
        assert!(pinned.pending_objects);
        assert_eq!(pinned.removed_files, 0);
        assert!(orphan.exists());
        drop(selected);
        let cleaned = kernel.maintain_service_collection()?;
        assert!(!cleaned.pending_objects);
        assert!(cleaned.removed_files > 0);
        assert!(!orphan.exists());
        assert!(
            kernel.read_file("note.txt", 1, 1, 4096)?.hits[0]
                .text
                .contains("retained source")
        );
        assert_eq!(
            std::fs::read_to_string(root.path().join("note.txt"))?,
            "retained source"
        );
        Ok(())
    }
    fn query(text: &str) -> SearchQuery {
        SearchQuery {
            text: text.into(),
            path_prefix: None,
            limit: 5,
            max_bytes: 4096,
        }
    }

    #[test]
    fn plain_bootstrap_reopens_and_refuses_a_malformed_retired_recipe_without_writes() -> Result<()>
    {
        let owner = tempfile::tempdir()?;
        let source = owner.path().join("source");
        let data = owner.path().join("data");
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&data)?;
        let source = source.canonicalize()?;
        let data = data.canonicalize()?;
        let original = b"retained evidence remains searchable";
        std::fs::write(source.join("memo.txt"), original)?;
        let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "fixture")?;
        kernel.configure_vectors(false)?;
        kernel.index_service_sources()?;
        assert!(!kernel.service_recovery_required()?);
        let token = kernel.status()?.publication.unwrap().token;
        let reopened =
            Kernel::open_service_collection_for_diagnostics(&source, Some(data), "fixture")?;
        assert_eq!(reopened.recover_service_publication()?, Some(token));
        assert!(!reopened.service_recovery_required()?);
        let database = reopened.store.directory().join("index.sqlite3");
        let database_before = std::fs::read(&database)?;
        let marker = reopened
            .store
            .directory()
            .join("current-runtime-bootstrap.json");
        std::fs::write(&marker, b"malformed retired recipe")?;
        for error in [
            reopened.service_recovery_required().unwrap_err(),
            reopened.recover_service_publication().unwrap_err(),
            reopened.index_service_sources().unwrap_err(),
            reopened.read_file("memo.txt", 1, 1, 4096).unwrap_err(),
        ] {
            assert_eq!(
                crate::diagnostics::indexing_failure_code(&error).as_deref(),
                Some("index_old_format")
            );
            assert!(
                error.is::<airk_store::index::IncompatibleIndex>(),
                "{error:#}"
            );
        }
        assert_eq!(std::fs::read(&marker)?, b"malformed retired recipe");
        assert_eq!(std::fs::read(&database)?, database_before);
        assert_eq!(reopened.store.plain_read()?.sequence(), token.generation);
        assert_eq!(std::fs::read(source.join("memo.txt"))?, original);
        Ok(())
    }

    #[test]
    fn concurrent_source_publications_and_queries_preserve_project_evidence() -> Result<()> {
        use std::sync::atomic::{AtomicBool, Ordering};
        let owner = tempfile::tempdir()?;
        let data = owner.path().join("data");
        std::fs::create_dir(&data)?;
        let mut kernels = Vec::new();
        for n in 0..4 {
            let source = owner.path().join(format!("source-{n}"));
            std::fs::create_dir(&source)?;
            for file in 0..16 {
                std::fs::write(
                    source.join(format!("file-{file}.txt")),
                    format!("projectmarker{n} Original fixture {file}.\n").repeat(32),
                )?;
            }
            let kernel = Kernel::open_service_collection(
                &source,
                Some(data.clone()),
                &format!("concurrent-{n}"),
            )?;
            kernel.configure_vectors(false)?;
            kernel.index_service_sources()?;
            kernels.push((source, kernel));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let reader_kernel = kernels[0].1.clone();
        let reader_stop = stop.clone();
        let reader = std::thread::spawn(move || -> Result<()> {
            while !reader_stop.load(Ordering::Acquire) {
                match reader_kernel.search(&query("projectmarker0")) {
                    Ok(result) => ensure!(
                        !result.hits.is_empty(),
                        "concurrent reader lost its project evidence"
                    ),
                    Err(error) if Kernel::service_enrichment_contention(&error) => {}
                    Err(error) => return Err(error.context("concurrent project query")),
                }
            }
            Ok(())
        });
        let outcome = std::thread::scope(|scope| -> Result<()> {
            let mut writers = Vec::new();
            for (n, (source, kernel)) in kernels.iter().enumerate() {
                writers.push(scope.spawn(move || -> Result<()> {
                    for turn in 0..8 {
                        for file in 0..16 {
                            std::fs::write(
                                source.join(format!("file-{file}.txt")),
                                format!("projectmarker{n} Updated fixture {file} turn {turn}.\n")
                                    .repeat(64),
                            )?;
                        }
                        kernel.index_service_sources().with_context(|| {
                            format!("concurrent source publication project {n} turn {turn}")
                        })?;
                        ensure!(
                            crate::service_execution::with_database_admission(|| kernel.status())?
                                .files
                                == 16,
                            "publication lost its source inventory"
                        );
                    }
                    Ok(())
                }));
            }
            for writer in writers {
                writer
                    .join()
                    .map_err(|_| anyhow::anyhow!("source publication thread failed"))??;
            }
            Ok(())
        });
        stop.store(true, Ordering::Release);
        reader
            .join()
            .map_err(|_| anyhow::anyhow!("source query thread failed"))??;
        outcome
    }
    #[test]
    fn missing_source_keeps_retained_reads_and_rejects_scan_or_rebuild_without_deleting_evidence()
    -> Result<()> {
        let owner = tempfile::tempdir()?;
        let source = owner.path().join("source");
        let data = owner.path().join("data");
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&data)?;
        std::fs::write(
            source.join("memo.md"),
            "# Copper harbor\nRetained copper harbor fixture.\n",
        )?;
        let project = crate::service_projects::registration(&source, &data, "retained")?;
        let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "retained")?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let token = kernel
            .status()?
            .publication
            .context("missing initial token")?
            .token;
        let saved = owner.path().join("source temporarily unavailable");
        std::fs::rename(&source, &saved)?;
        assert!(crate::service_projects::validate(&project).is_err());
        crate::service_projects::validate_retained(&project)?;
        let reopened = Kernel::open_service_collection_for_diagnostics(
            Path::new(&project.root),
            Some(data.clone()),
            "retained",
        )?;
        assert!(!reopened.search(&query("copper"))?.hits.is_empty());
        assert!(matches!(
            reopened
                .status()?
                .source_availability
                .context("source observation missing")?
                .state,
            crate::service_projects::SourceState::Unavailable
        ));
        for result in [
            reopened.index().map(|_| ()),
            reopened.index_paths(&["memo.md".into()]).map(|_| ()),
            reopened
                .rebuild_service(Sha256Digest::from_bytes([67; 32]))
                .map(|_| ()),
        ] {
            assert!(
                result
                    .err()
                    .context("missing source permitted indexing")?
                    .is::<crate::service_projects::SourceUnavailable>()
            );
        }
        assert_eq!(
            reopened
                .status()?
                .publication
                .context("lost publication")?
                .token,
            token
        );
        assert!(!reopened.search(&query("copper"))?.hits.is_empty());
        std::fs::rename(saved, &source)?;
        crate::service_projects::validate(&project)?;
        reopened.index()?;
        assert!(matches!(
            reopened
                .status()?
                .source_availability
                .context("source observation missing")?
                .state,
            crate::service_projects::SourceState::Available
        ));
        assert_eq!(
            std::fs::read_to_string(source.join("memo.md"))?,
            "# Copper harbor\nRetained copper harbor fixture.\n"
        );
        Ok(())
    }

    #[test]
    fn missing_source_diagnostic_open_never_initializes_unbound_state() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let root = owner.path().canonicalize()?.join("missing-source");
        let data = owner.path().join("new-data");
        assert!(
            Kernel::open_service_collection_for_diagnostics(&root, Some(data.clone()), "retained")
                .is_err()
        );
        assert!(!data.exists() && !root.exists());
        std::fs::create_dir(&data)?;
        assert!(
            Kernel::open_service_collection_for_diagnostics(&root, Some(data.clone()), "retained")
                .is_err()
        );
        assert_eq!(std::fs::read_dir(data)?.count(), 0);
        assert!(
            Kernel::open_service_collection_for_diagnostics(
                root.join("../alias"),
                Some(owner.path().into()),
                "retained"
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn service_replacement_switches_fresh_incarnation_while_old_request_remains_readable()
    -> Result<()> {
        let source = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        std::fs::write(
            source.path().join("memo.md"),
            "# Amber harbor\nOriginal amber harbor source.\n",
        )?;
        let kernel =
            Kernel::open_service_collection(source.path(), Some(data.path().into()), "fixture")?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let policy = kernel.configure_usage(airk_core::usage::RecordingMode::AggregatesOnly)?;
        let usage_directory = kernel.store.managed_collection_directory()?.to_path_buf();
        airk_store::usage::UsageStore::open(&usage_directory, &kernel.usage_scope(), &policy)?
            .context("usage ledger missing")?;
        let span = kernel.usage_span(
            airk_core::usage::UsageOperation::Status,
            airk_core::usage::ClientFamily::Cli,
        );
        kernel.finish_usage(
            span,
            None,
            0,
            false,
            airk_core::usage::ResponseRepresentation::LogicalResultJson,
        );
        let usage = kernel.usage_report(30)?;
        assert_eq!(usage.report.calls, 1);
        let old = kernel.refresh_service_snapshot()?;
        let old_token = old
            .status()?
            .publication
            .context("old publication missing")?
            .token;
        assert!(!old.search(&query("amber"))?.hits.is_empty());
        let changed = "# Cobalt harbor\nReplacement cobalt harbor source.\n";
        std::fs::write(source.path().join("memo.md"), changed)?;
        let token = kernel.rebuild_service(Sha256Digest::from_bytes([11; 32]))?;
        assert_ne!(old_token.incarnation, token.incarnation);
        let current = kernel.refresh_service_snapshot()?;
        assert_eq!(
            current
                .status()?
                .publication
                .context("new publication missing")?
                .token,
            token
        );
        assert!(!current.search(&query("cobalt"))?.hits.is_empty());
        assert!(current.search(&query("amber"))?.hits.is_empty());
        assert!(!old.search(&query("amber"))?.hits.is_empty());
        assert!(!current.vectors_enabled()?);
        let after = current.usage_report(30)?;
        assert_eq!(after.report.calls, usage.report.calls + 1);
        assert_eq!(
            after.report.operations[&airk_core::usage::UsageOperation::Reindex].calls,
            1
        );
        for (operation, summary) in &usage.report.operations {
            assert_eq!(
                serde_json::to_value(after.report.operations.get(operation))?,
                serde_json::to_value(summary)?
            );
        }
        assert_eq!(
            serde_json::to_value(&after.report.scope)?,
            serde_json::to_value(&usage.report.scope)?
        );
        assert_eq!(
            current.usage_policy()?.mode,
            airk_core::usage::RecordingMode::AggregatesOnly
        );
        assert_eq!(
            std::fs::read_to_string(source.path().join("memo.md"))?,
            changed
        );
        let reopened =
            Kernel::open_service_collection(source.path(), Some(data.path().into()), "fixture")?;
        assert_eq!(
            reopened
                .status()?
                .publication
                .context("reopened publication missing")?
                .token,
            token
        );
        let old_directory = old.store.directory().to_path_buf();
        assert_eq!(kernel.retire_service_incarnations()?.removed_directories, 0);
        drop(old);
        assert_eq!(kernel.retire_service_incarnations()?.removed_directories, 1);
        assert!(!old_directory.exists());
        assert_eq!(kernel.recover_service_publication()?, Some(token));
        assert!(
            !old_directory.exists(),
            "recovery resurrected a retired initial slot"
        );
        Ok(())
    }

    #[test]
    fn service_replacement_quota_failure_preserves_last_readable_head_and_source() -> Result<()> {
        let source = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        std::fs::write(source.path().join("memo.md"), "Original quartz harbor.\n")?;
        let kernel =
            Kernel::open_service_collection(source.path(), Some(data.path().into()), "fixture")?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let before = kernel
            .status()?
            .publication
            .context("publication missing")?
            .token;
        let quota = airk_store::quota::Quota::open_service(data.path())?;
        let used = quota.status()?;
        let existing = &used.collections["fixture"];
        let mut policy = crate::storage::QuotaPolicy::default();
        policy.collections.insert(
            "fixture".into(),
            existing.used_bytes + existing.reserved_bytes,
        );
        quota.configure(policy)?;
        std::fs::write(source.path().join("memo.md"), "Later original user edit.\n")?;
        assert!(
            kernel
                .rebuild_service(Sha256Digest::from_bytes([12; 32]))
                .is_err()
        );
        assert_eq!(
            kernel
                .refresh_service_snapshot()?
                .status()?
                .publication
                .context("prior publication missing")?
                .token,
            before
        );
        assert!(!kernel.search(&query("quartz"))?.hits.is_empty());
        let reopened =
            Kernel::open_service_collection(source.path(), Some(data.path().into()), "fixture")?;
        assert_eq!(
            reopened
                .status()?
                .publication
                .context("preserved publication missing")?
                .token,
            before
        );
        reopened.retire_service_incarnations()?;
        assert_eq!(
            std::fs::read_to_string(source.path().join("memo.md"))?,
            "Later original user edit.\n"
        );
        Ok(())
    }

    #[test]
    fn replacement_rebuild_publishes_with_a_reported_over_budget_document() -> Result<()> {
        let source = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        std::fs::write(
            source.path().join("memo.md"),
            "# Basalt harbor\nBasalt harbor.\n",
        )?;
        let attributes = (0..1025)
            .map(|index| format!(" a{index}=\"v\""))
            .collect::<String>();
        std::fs::write(
            source.path().join("wide.xml"),
            format!("<root{attributes}>text</root>"),
        )?;
        let kernel =
            Kernel::open_service_collection(source.path(), Some(data.path().into()), "fixture")?;
        kernel.configure_vectors(false)?;
        let report = kernel.index()?;
        let skipped = report
            .skipped
            .iter()
            .find(|file| file.path == "wide.xml")
            .context("over-budget document was not reported")?;
        assert_eq!(skipped.code.as_deref(), Some("extraction_budget_exceeded"));
        std::fs::write(
            source.path().join("memo.md"),
            "# Gneiss harbor\nGneiss harbor.\n",
        )?;
        let token = kernel.rebuild_service(Sha256Digest::from_bytes([13; 32]))?;
        let current = kernel.refresh_service_snapshot()?;
        assert_eq!(
            current
                .status()?
                .publication
                .context("rebuilt publication missing")?
                .token,
            token
        );
        assert!(!current.search(&query("gneiss"))?.hits.is_empty());
        let coverage = current.coverage(false)?;
        assert_eq!(coverage.extraction_failed, 1);
        assert_eq!(coverage.extraction_budget_exceeded, 1);
        assert_eq!(
            coverage.current + coverage.extraction_failed,
            coverage.eligible
        );
        Ok(())
    }
}

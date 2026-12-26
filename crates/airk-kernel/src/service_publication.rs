// SPDX-License-Identifier: Apache-2.0
//! Replacement coordination; selection, ownership and bytes stay in store.
use crate::{Kernel, RefreshRequest};
use airk_core::identity::{RevisionToken, Sha256Digest};
use airk_store::service::collection;
use anyhow::{Context, Result, ensure};
use std::sync::Arc;

/// Whether this error proves that the index is damaged or has another format.
fn holds_nothing(error: &anyhow::Error) -> bool {
    error.is::<airk_store::index::IncompatibleIndex>()
        || airk_store::index::is_corrupt_index_error(error)
}

/// Whether the present index has readable content of one of `paths`, which other
/// programs hold. It reads only these files, and ends at the first one. If the
/// index cannot tell at the moment, it counts as having the content.
fn keeps_content_of(
    store: &airk_store::FileStore,
    paths: &std::collections::BTreeSet<String>,
) -> Result<bool> {
    let present = store
        .plain_index_present()
        .and_then(|present| present.then(|| store.plain_read()).transpose());
    let read = match present {
        Ok(Some(read)) => read,
        Ok(None) => return Ok(false),
        Err(error) => return Ok(!holds_nothing(&error)),
    };
    for path in paths {
        crate::service_execution::checkpoint()?;
        if read.holds_content(path).unwrap_or(true) {
            return Ok(true);
        }
    }
    Ok(false)
}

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
        let selected = self.refresh_service_snapshot()?;
        selected.store.require_current_runtime_format()?;
        selected.current_scope()?;
        Ok(())
    }

    pub fn recover_service_publication(&self) -> Result<Option<RevisionToken>> {
        ensure!(
            self.service_collection.is_some(),
            "service collection required"
        );
        crate::service_execution::checkpoint()?;
        let selected = self.refresh_service_snapshot()?;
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
        let selection = Arc::new(self.while_busy(|| collection.try_select())?);
        let mut selected = self.clone();
        selected.store = self.inherit_shared_models(selection.store.clone())?;
        selected.service_selection = Some(selection);
        Ok(selected)
    }
    pub fn rebuild_service(&self, job: Sha256Digest) -> Result<RevisionToken> {
        self.rebuild_service_for(
            job,
            RefreshRequest {
                explicit: true,
                ..RefreshRequest::default()
            },
        )
    }
    /// Build and verify a replacement index, then select it in one step. Its
    /// own scan is recorded as the folder's check for `request`.
    pub fn rebuild_service_for(
        &self,
        job: Sha256Digest,
        request: RefreshRequest,
    ) -> Result<RevisionToken> {
        self.source_policy_for_work()?;
        self.require_service_sources()?;
        let collection = self
            .service_collection
            .as_ref()
            .context("replacement rebuilding requires a service project owner")?;
        collection.recover_abandoned_replacement()?;
        let previous = match self.refresh_service_snapshot() {
            Ok(selected) => Some(selected),
            Err(error) if airk_store::index::is_corrupt_index_error(&error) => None,
            Err(error) => return Err(error),
        };
        // A damaged or incompatible index has nothing that a rebuild could lose.
        let mut unusable = false;
        let scope = match &previous {
            Some(previous) => match previous.current_scope() {
                Ok(scope) => scope,
                Err(error) if holds_nothing(&error) => {
                    unusable = true;
                    None
                }
                Err(error) => return Err(error),
            },
            None => None,
        };
        let expected = previous
            .as_ref()
            .zip(scope.as_ref())
            .and_then(|(prev, scope)| {
                prev.store
                    .current_read(scope)
                    .and_then(|read| read.token())
                    .inspect_err(|error| unusable |= holds_nothing(error))
                    .ok()
            });
        let mut replacement =
            collection.begin_replacement(crate::service_broker::new_instance_id()?, job)?;
        let mut next = self.clone();
        // The unpublished replacement is not the session's selected request
        // store. Build and qualify it through ordinary strict readers.
        next.native_owner = Arc::new(std::sync::Mutex::new(None));
        next.store = self.inherit_shared_models(replacement.store())?;
        next.service_selection = None;
        next.request_publication = None;
        let settings = match &previous {
            Some(previous) => collection::copy_settings(
                &previous.store,
                &next.store,
                &self.root_id(),
                &self.collection_quota()?,
            )?,
            None => collection::settings_digest(&next.store, &self.root_id())?,
        };
        next.rebuild_extraction_policy()?;
        next.scan_limits()?;
        next.configured_roots()?;
        let (_report, receipt, held_paths) =
            next.index_current_requested_with_in_use(true, true, request)?;
        let held_count = usize::try_from(receipt.proof.in_use_files).unwrap_or(usize::MAX);
        if held_count > 0
            && let Some(previous) = previous.as_ref().filter(|_| !unusable)
            && keeps_content_of(&previous.store, &held_paths)?
        {
            return Err(anyhow::Error::new(airk_ingest::SourceFileInUse).context(
                "another program is using an indexed file; the current index stays selected",
            ));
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
        let (coverage, in_use_unreadable) =
            next.coverage_with_in_use(true, airk_ingest::inventory::InventoryLimits::default())?;
        // A deterministic per-file extraction failure (malformed or over-budget
        // input) must not block replacement forever. It stays reported in the
        // refreshed coverage; every other incomplete measurement still refuses.
        // Never-indexed files held by another program during the scan are also
        // accounted for; already-indexed held files were refused above.
        ensure!(
            coverage.indexed
                && (coverage.scan_complete
                    || (in_use_unreadable > 0
                        && in_use_unreadable == coverage.unreadable
                        && !coverage.budget_exhausted))
                && !coverage.budget_exhausted
                && !coverage.source_configuration_pending
                && coverage.stale == 0
                && coverage.missing == 0
                && coverage.capacity_blocked == 0
                && coverage.unreadable == in_use_unreadable
                && in_use_unreadable <= held_count
                && coverage.pending_removals == 0
                && coverage.current.checked_add(coverage.extraction_failed)
                    == Some(coverage.eligible),
            "sources or configuration changed during replacement; keep the current index and reconcile before retrying"
        );
        if let Some(previous) = &previous {
            ensure!(
                collection::settings_digest(&previous.store, &self.root_id())? == settings
                    && collection::settings_digest(&next.store, &self.root_id())? == settings,
                "replacement configuration plan expired"
            );
        } else {
            ensure!(
                collection::settings_digest(&next.store, &self.root_id())? == settings,
                "replacement configuration plan expired"
            );
        }
        crate::service_execution::checkpoint()?;
        let token = match &previous {
            Some(previous) => replacement.commit_from_store(expected, settings, &previous.store)?,
            None => replacement.commit(None, settings)?,
        };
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
        use airk_store::index::IncompatibleIndex;
        use std::fs;

        let owner = crate::unlinked_tempdir()?;
        let source = owner.path().join("source");
        let data = owner.path().join("data");
        fs::create_dir(&source)?;
        let original = b"original harbor evidence\n";
        fs::write(source.join("sample.txt"), original)?;
        let runtime = owner.path().join("runtime");
        let shared_models = runtime.join("model-files-1.4");
        fs::create_dir_all(&shared_models)?;
        let shared = shared_models.join("model.json");
        fs::write(&shared, b"retired shared model bytes")?;
        let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "local")?
            .with_retired_runtime_models(&runtime);
        kernel.index_service_sources()?;

        let directory = kernel.store.directory();
        let previous_scope = kernel.current_scope()?.context("missing original scope")?;
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/vector-engine-predecessor/local.sqlite");
        let database = directory.join("index.sqlite3");
        fs::copy(fixture, &database)?;
        let assets = directory.join("objects/models");
        fs::create_dir_all(&assets)?;
        let model = assets.join("saved-model");
        fs::write(&model, b"retired model bytes")?;
        let vector_policy = directory.join("vector-policy.json");
        fs::write(&vector_policy, b"deliberately invalid saved settings")?;

        let before = fs::read(&database)?;
        assert!(
            kernel
                .search(&query("harbor"))
                .unwrap_err()
                .is::<IncompatibleIndex>()
        );
        assert!(
            kernel
                .index_service_sources()
                .unwrap_err()
                .is::<IncompatibleIndex>()
        );
        let refused = kernel.status_summary()?;
        assert_eq!(refused["index_error"]["code"], "index_old_format");
        assert_eq!(refused["index_error"]["retryable"], false);
        assert_eq!(
            refused["retired_vector_inputs"],
            serde_json::json!(["model-files-1.4", "objects/models", "vector-policy.json"])
        );
        assert_eq!(fs::read(&database)?, before);

        let token = kernel.rebuild_service(Sha256Digest::from_bytes([10; 32]))?;
        assert_ne!(token.incarnation, previous_scope.incarnation);
        let next = kernel.refresh_service_snapshot()?;
        assert_eq!(next.status()?.publication.unwrap().token, token);
        assert_eq!(
            next.search(&query("harbor"))?.hits[0].citation.path,
            "sample.txt"
        );
        assert_eq!(fs::read(&model)?, b"retired model bytes");
        assert_eq!(fs::read(&shared)?, b"retired shared model bytes");
        assert_eq!(
            fs::read(&vector_policy)?,
            b"deliberately invalid saved settings"
        );
        assert_eq!(fs::read(source.join("sample.txt"))?, original);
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

    /// Four projects of one data root publish at once, each as the service
    /// does it: under its own work grant, whose wait for the shared storage
    /// ledger is longer than that of ungranted work.
    #[test]
    fn concurrent_source_publications_and_queries_preserve_project_evidence() -> Result<()> {
        use crate::service_execution::{ExecutionScope, activate, run};
        use airk_core::{
            identity::Incarnation, service::WorkerIdentity, service_resources::WorkAllowance,
        };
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
            for (n, (source, kernel)) in (0u8..).zip(&kernels) {
                let project = crate::service_projects::registration(
                    source,
                    &data,
                    &format!("concurrent-{n}"),
                )?;
                let identity = WorkerIdentity {
                    service: Incarnation::from_bytes([1; 16]),
                    worker: Incarnation::from_bytes([n + 2; 16]),
                    project: project.binding,
                    fencing_generation: 1,
                };
                let owner = ExecutionScope::new();
                owner.install(&data, identity)?;
                writers.push(scope.spawn(move || -> Result<()> {
                    let _bound = owner.bind_thread();
                    for turn in 0..8 {
                        for file in 0..16 {
                            std::fs::write(
                                source.join(format!("file-{file}.txt")),
                                format!("projectmarker{n} Updated fixture {file} turn {turn}.\n")
                                    .repeat(64),
                            )?;
                        }
                        let grant = WorkAllowance {
                            id: Incarnation::from_bytes([turn + 1; 16]),
                            identity,
                            job: Sha256Digest::from_bytes([turn + 1; 32]),
                            extraction_threads: 1,
                            inference_threads: 1,
                            working_memory_bytes: 256 << 20,
                            background_io_bytes_per_second: 32 << 20,
                            ttl_ms: 300_000,
                        };
                        activate(&grant)?;
                        run(grant, || kernel.index_service_sources()).with_context(|| {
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
        let usage_directory = kernel.store.managed_collection_directory()?.to_path_buf();
        let usage_path = usage_directory.join("usage.sqlite3");
        let policy_path = usage_directory.join("usage-policy.json");
        let schema: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/schema/airk-state-1/usage.base.objects.json"
        ))?;
        let database = rusqlite::Connection::open(&usage_path)?;
        for kind in ["table", "index", "trigger", "view"] {
            for object in schema.as_array().context("legacy usage schema entries")? {
                // SQLite creates its own sequence table with AUTOINCREMENT.
                if object["type"] == kind
                    && object["name"] != "sqlite_sequence"
                    && let Some(sql) = object["sql"].as_str()
                {
                    database.execute_batch(sql)?;
                }
            }
        }
        use sha2::{Digest, Sha256};

        let scope = serde_json::json!({
            "collection": "fixture",
            "root_binding": <[u8; 32]>::from(Sha256::digest(kernel.root_id().as_bytes())),
        });
        database.execute(
            "INSERT INTO meta VALUES ('scope', ?1), ('incarnation', ?2)",
            [scope.to_string(), "0123456789abcdef0123456789abcdef".into()],
        )?;
        drop(database);
        let original_usage = std::fs::read(&usage_path)?;
        let original_policy = br#"{"mode":"aggregates_only","aggregate_retention_days":7,"diagnostic_retention_hours":24,"max_collection_bytes":1048576,"max_data_root_bytes":33554432}"#;
        std::fs::write(&policy_path, original_policy)?;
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
        assert_eq!(std::fs::read(&usage_path)?, original_usage);
        assert_eq!(std::fs::read(&policy_path)?, original_policy);
        assert!(!usage_directory.join("usage.lock").try_exists()?);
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
        use std::io::{Cursor, Write};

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
            format!("<root{attributes}>Moonstone harbor</root>"),
        )?;
        // The same attribute limit applies inside DOCX, where lexical fallback
        // cannot retain the package as readable text.
        let mut docx = zip::ZipWriter::new(Cursor::new(Vec::new()));
        docx.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )?;
        write!(
            docx,
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body{attributes}/></w:document>"#
        )?;
        std::fs::write(source.path().join("wide.docx"), docx.finish()?.into_inner())?;
        let kernel =
            Kernel::open_service_collection(source.path(), Some(data.path().into()), "fixture")?;
        kernel.configure_vectors(false)?;
        let report = kernel.index()?;
        assert!(report.skipped.iter().all(|file| file.path != "wide.xml"));
        let skipped = report
            .skipped
            .iter()
            .find(|file| file.path == "wide.docx")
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
        assert!(
            current
                .search(&query("moonstone"))?
                .hits
                .iter()
                .any(|hit| hit.citation.path == "wide.xml")
        );
        let coverage = current.coverage(false)?;
        assert_eq!(coverage.extraction_failed, 1);
        assert_eq!(coverage.extraction_budget_exceeded, 1);
        assert_eq!(
            coverage.current + coverage.extraction_failed,
            coverage.eligible
        );
        Ok(())
    }

    /// Setup repairs a damaged index by a rebuild. What such an index cannot
    /// give any more needs no protection, so a file in use does not stop the
    /// repair, also when the index still lists it. An intact index is kept.
    #[test]
    fn a_damaged_index_rebuilds_while_one_of_its_files_is_in_use() -> Result<()> {
        type Damage = fn(&std::path::Path) -> Result<()>;
        type Case<'a> = (
            &'static str,
            &'a dyn Fn(&std::path::Path) -> Result<()>,
            bool,
        );
        let change = |sql: &'static str| {
            move |slot: &std::path::Path| -> Result<()> {
                let database = slot.join(airk_store::index::DATABASE_FILE);
                let changed = rusqlite::Connection::open(database)?.execute(sql, [])?;
                ensure!(changed > 0, "no row was damaged");
                Ok(())
            }
        };
        let garbage: Damage = |slot| {
            let database = slot.join(airk_store::index::DATABASE_FILE);
            Ok(std::fs::write(database, b"corrupted non-sqlite bytes")?)
        };
        let marker: Damage = |slot| Ok(std::fs::write(slot.join("fts5-rebuild.json"), b"")?);
        let scope = change("UPDATE meta SET value=x'7b' WHERE key='scope'");
        let state = change("UPDATE meta SET value=x'7b' WHERE key='collection_state'");
        let content = change(
            "UPDATE payloads SET body=x'00' WHERE digest=(SELECT payload FROM files WHERE path='held.txt')",
        );
        let record = change("UPDATE files SET record=x'7b' WHERE path='held.txt'");
        let swapped = change(
            "UPDATE files SET payload=(SELECT payload FROM files WHERE path='free.txt') WHERE path='held.txt'",
        );
        let source = change("UPDATE files SET source_hash=zeroblob(32) WHERE path='held.txt'");
        let other = change("UPDATE files SET record=x'7b' WHERE path='free.txt'");
        let cases: [Case; 10] = [
            ("intact", &|_| Ok(()), false),
            ("another file damaged", &other, false),
            ("not a database", &garbage, true),
            ("interrupted rebuild", &marker, true),
            ("scope", &scope, true),
            ("collection state", &state, true),
            ("content of the file", &content, true),
            ("record of the file", &record, true),
            ("content of another file", &swapped, true),
            ("record of an older content", &source, true),
        ];
        for (label, damage, rebuilds) in cases {
            let owner = crate::unlinked_tempdir()?;
            let (source, data) = (owner.path().join("source"), owner.path().join("data"));
            std::fs::create_dir(&source)?;
            std::fs::write(source.join("free.txt"), b"harbor lantern signal\n")?;
            std::fs::write(source.join("held.txt"), b"harbor beacon signal\n")?;
            let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "damaged")?;
            kernel.index_service_sources()?;
            let slot = kernel.store.directory().to_path_buf();
            drop(kernel);
            damage(&slot).context(label)?;

            let _held = airk_ingest::inject_in_use(&source.join("held.txt"));
            let opened = Kernel::open_service_collection_for_diagnostics(
                &source,
                Some(data.clone()),
                "damaged",
            )?
            .with_expected_source_policy(None)?;
            let rebuilt = opened.rebuild_service(Sha256Digest::from_bytes([0x46; 32]));
            if !rebuilds {
                let refused = rebuilt.unwrap_err();
                assert!(
                    refused.is::<airk_ingest::SourceFileInUse>(),
                    "{label}: {refused:#}"
                );
                continue;
            }
            rebuilt.with_context(|| format!("{label}: the repair failed"))?;
            let fresh = opened.refresh_service_snapshot()?;
            assert!(!fresh.search(&query("lantern"))?.hits.is_empty(), "{label}");
            assert!(fresh.search(&query("beacon"))?.hits.is_empty(), "{label}");
            let check = fresh.store.plain_read()?.reconciliation()?;
            assert_eq!(check.context("no check")?.in_use_files, 1, "{label}");
        }
        Ok(())
    }

    #[test]
    fn corrupt_index_rebuilds_to_searchable_publication() -> Result<()> {
        for (label, target_file, corrupt_bytes) in [
            ("non_sqlite_garbage", "db", b"corrupted non-sqlite bytes".as_slice()),
            (
                "corrupted_sqlite_header",
                "db",
                b"SQLite format 3\0\xff\xff\xff\xffcorrupt_body_bytes_that_fail_sqlite_header_check_1234567890123456789012345678901234567890"
                    .as_slice(),
            ),
            ("empty_sqlite_file", "db", b"".as_slice()),
            ("empty_active_json", "active", b"".as_slice()),
            ("truncated_active_json", "active", b"{\"version\":140".as_slice()),
            ("invalid_active_json", "active", b"not json at all".as_slice()),
            ("deleted_index_sqlite3_with_wal_shm", "delete_db_sidecars", b"".as_slice()),
            ("deleted_active_incarnation_slot", "delete_slot", b"".as_slice()),
        ] {
            let owner = crate::unlinked_tempdir()?;
            let source = owner.path().join("source");
            let data = owner.path().join("data");
            std::fs::create_dir(&source)?;
            std::fs::write(
                source.join("lantern.txt"),
                b"harbor lantern signal for corrupt rebuild test\n",
            )?;
            let kernel =
                Kernel::open_service_collection(&source, Some(data.clone()), "corrupt-case")?;
            kernel.index_service_sources()?;
            assert!(
                !kernel.search(&query("lantern"))?.hits.is_empty(),
                "{label}: baseline search should succeed"
            );
            let slot_dir = kernel.store.directory().to_path_buf();
            let db_path = slot_dir.join(airk_store::index::DATABASE_FILE);
            let active_path = data
                .join("collections-1.4")
                .join("corrupt-case")
                .join("active.json");
            assert!(db_path.is_file(), "{label}: index database missing");
            assert!(active_path.is_file(), "{label}: active.json missing");
            drop(kernel);

            match target_file {
                "db" => std::fs::write(&db_path, corrupt_bytes)?,
                "active" => std::fs::write(&active_path, corrupt_bytes)?,
                "delete_db_sidecars" => {
                    std::fs::remove_file(&db_path)?;
                    std::fs::write(slot_dir.join("index.sqlite3-wal"), b"stale wal")?;
                    std::fs::write(slot_dir.join("index.sqlite3-shm"), b"stale shm")?;
                }
                "delete_slot" => std::fs::remove_dir_all(&slot_dir)?,
                _ => unreachable!(),
            }

            let opened = Kernel::open_service_collection_for_diagnostics(
                &source,
                Some(data.clone()),
                "corrupt-case",
            )?
            .with_expected_source_policy(None)?;
            let token = opened
                .rebuild_service(Sha256Digest::from_bytes([0x44; 32]))
                .with_context(|| format!("{label}: rebuild over corrupt index failed"))?;
            let fresh = opened.refresh_service_snapshot()?;
            assert_eq!(
                fresh
                    .status()?
                    .publication
                    .context("rebuilt publication missing")?
                    .token,
                token
            );
            let hits = fresh.search(&query("lantern"))?.hits;
            assert!(
                hits.iter().any(|hit| hit.citation.path == "lantern.txt"),
                "{label}: rebuilt index is not searchable: {hits:?}"
            );
        }
        Ok(())
    }
}

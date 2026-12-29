// SPDX-License-Identifier: Apache-2.0
//! Read-only, revision-bound verification of retained source and extraction inputs.
use crate::Kernel;
use airk_core::{evidence::RevisionEnvelope, identity::RevisionToken};
use airk_store::{blobs::MissingRetainedObject, current::postings::Lookup};
use anyhow::{Context, Result, ensure};
use serde::Serialize;

/// Fixed operation context for durable failure codes; never contains source paths.
#[derive(Debug)]
pub struct IndexFailureStage(pub &'static str);
impl std::fmt::Display for IndexFailureStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for IndexFailureStage {}

/// The owner-private raw log sink needs native open diagnostics without
/// changing public error Display/source or adding a dependency back to Ingest.
/// Never return this detail through a read/control/error wire response.
pub fn private_native_name_boundary_detail(
    cause: &(dyn std::error::Error + 'static),
) -> Option<String> {
    cause
        .downcast_ref::<airk_ingest::native_name_boundary::NativeNameBoundaryUnavailable>()?
        .private_open_detail()
}

pub(crate) use airk_store::diagnostics::index_maintenance_error;
use airk_store::diagnostics::record_private_index_error;
pub use airk_store::diagnostics::{
    INDEX_MAINTENANCE_ERROR_CODE, with_private_index_maintenance_log,
};

/// The fixed job code for a linked Git exclusion failure, without control data.
pub fn git_reference_failure_code(error: &anyhow::Error) -> Option<&'static str> {
    if let Some(cause) = error.downcast_ref::<airk_ingest::GitReferenceFailure>() {
        return Some(cause.code());
    }
    error
        .downcast_ref::<airk_ingest::native_name_boundary::NativeNameBoundaryUnavailable>()
        .filter(|cause| cause.reason() == "ignore_control_git_reference")
        .map(|_| "ignore_control_git_reference")
}

pub fn indexing_failure_code(error: &anyhow::Error) -> Option<String> {
    if let Some(code) = git_reference_failure_code(error) {
        return Some(code.into());
    }
    let cause = airk_store::diagnostics::failure_code(error).or_else(|| {
        if error.is::<airk_store::blobs::MissingRetainedObject>() {
            return Some("retained_object_missing".into());
        }
        // Fixed messages/prefixes map to fixed codes. Dynamic suffixes, paths,
        // raw SQL and arbitrary exception text never enter the service ring.
        error.chain().find_map(|cause| {
            Some(
                match cause.to_string().as_str() {
                    "current inventory artifact missing" => "inventory_artifact_missing",
                    "current inventory overflow" => "inventory_overflow",
                    "current inventory admission exceeded" => "inventory_admission_exceeded",
                    "prior extraction profile missing" => "prior_extraction_profile_missing",
                    "current FTS5 physical index digest mismatch" => {
                        "lexical_physical_digest_mismatch"
                    }
                    "current lexical manifest digest or encoding mismatch" => {
                        "lexical_manifest_mismatch"
                    }
                    message if message.starts_with("corpus exceeds configured byte limit: ") => {
                        "source_byte_limit_exceeded"
                    }
                    message
                        if message
                            .starts_with("extracted corpus exceeds configured byte limit: ") =>
                    {
                        "extracted_byte_limit_exceeded"
                    }
                    message if message.starts_with("corpus exceeds configured file count: ") => {
                        "source_file_limit_exceeded"
                    }
                    _ => return None,
                }
                .into(),
            )
        })
    });
    match error.downcast_ref::<IndexFailureStage>() {
        Some(stage) => Some(format!(
            "index_{}_{}",
            stage.0,
            cause.as_deref().unwrap_or("failed")
        )),
        None => cause,
    }
}

#[derive(Debug, Serialize)]
pub struct IntegrityFailure {
    pub path: String,
    pub component: &'static str,
    pub kind: &'static str,
}

#[derive(Debug, Serialize)]
pub struct IntegrityReport {
    pub publication: RevisionEnvelope,
    pub from_start: bool,
    pub total_files: u64,
    /// Files for which verification was attempted on this page.
    pub checked_files: usize,
    pub verified_sources: usize,
    pub verified_extractions: usize,
    pub checked_source_bytes: u64,
    pub checked_extraction_bytes: u64,
    pub failed_objects: usize,
    pub failures: Vec<IntegrityFailure>,
    pub failures_truncated: usize,
    pub skipped_large: usize,
    /// Enumeration reached the end; skipped or failed objects remain unverified.
    pub complete: bool,
    pub next_after: Option<String>,
}

impl IntegrityReport {
    fn failure(&mut self, path: &str, component: &'static str, error: &anyhow::Error) {
        record_private_index_error(error);
        self.failed_objects += 1;
        if self.failures.len() < 8 {
            self.failures.push(IntegrityFailure {
                path: path.into(),
                component,
                kind: if error.downcast_ref::<MissingRetainedObject>().is_some() {
                    "missing"
                } else if error.downcast_ref::<std::io::Error>().is_some() {
                    "unavailable"
                } else {
                    "invalid"
                },
            });
        } else {
            self.failures_truncated += 1;
        }
    }
}

impl Kernel {
    /// Verifies only retained derived inputs. It never scans live sources,
    /// recovers a journal, obtains a writer, or repairs missing objects.
    pub fn diagnose_current(
        &self,
        revision: Option<RevisionToken>,
        after: Option<&str>,
        max_files: usize,
        max_bytes: u64,
    ) -> Result<IntegrityReport> {
        crate::service_execution::progress_phase(airk_core::service_progress::WorkPhase::Verifying);
        ensure!(
            (1..=128).contains(&max_files)
                && (1..=512 * 1024 * 1024).contains(&max_bytes)
                && after.is_none_or(|value| !value.is_empty() && value.len() <= 4096),
            "invalid retained integrity diagnostic bounds"
        );
        ensure!(
            after.is_none() || revision.is_some(),
            "continuing retained integrity verification requires its exact revision"
        );
        let read = self.current_reader()?;
        read.verify_lexical_integrity()?;
        let publication = crate::current::runtime::envelope(&read)?;
        ensure!(
            revision.is_none_or(|expected| expected == publication.token),
            "retained integrity revision changed; restart verification at the current head"
        );
        let total_files = read
            .collection_state()?
            .context("current collection configuration missing")?
            .counts
            .files;
        let page = read.lookup_paths(Lookup::Files, "", after, max_files + 1)?;
        let mut report = IntegrityReport {
            publication,
            from_start: after.is_none(),
            total_files,
            checked_files: 0,
            verified_sources: 0,
            verified_extractions: 0,
            checked_source_bytes: 0,
            checked_extraction_bytes: 0,
            failed_objects: 0,
            failures: Vec::new(),
            failures_truncated: 0,
            skipped_large: 0,
            complete: false,
            next_after: after.map(str::to_owned),
        };
        let mut admitted_bytes = 0u64;
        let mut visited = 0usize;
        for path in page.paths.iter().take(max_files) {
            let artifact = match read.artifact(path) {
                Ok(Some(artifact)) => artifact,
                result => {
                    let error = result
                        .err()
                        .unwrap_or_else(|| anyhow::anyhow!("current catalog artifact missing"));
                    report.failure(path, "catalog", &error);
                    report.checked_files += 1;
                    visited += 1;
                    report.next_after = Some(path.clone());
                    continue;
                }
            };
            let Some(reference) = artifact.retained.as_ref() else {
                report.failure(
                    path,
                    "catalog",
                    &anyhow::anyhow!("current retained reference missing"),
                );
                report.checked_files += 1;
                visited += 1;
                report.next_after = Some(path.clone());
                continue;
            };
            let bytes = (artifact.bytes as u64)
                .checked_add(reference.object_bytes as u64)
                .context("retained diagnostic byte overflow")?;
            if bytes > max_bytes {
                report.skipped_large += 1;
                visited += 1;
                report.next_after = Some(path.clone());
                continue;
            }
            if admitted_bytes.saturating_add(bytes) > max_bytes {
                break;
            }
            admitted_bytes += bytes;
            report.checked_files += 1;
            visited += 1;
            report.next_after = Some(path.clone());
            // A utf8 file's stored source is hashed; other files keep no
            // source (Q5), so only the record's source hash is checked.
            let source = if read.retained_source_available(&artifact) {
                read.read_retained_source(&artifact).map(|_| ())
            } else {
                read.verify_retained_source(&artifact)
            };
            match source {
                Ok(()) => {
                    report.verified_sources += 1;
                    report.checked_source_bytes += artifact.bytes as u64;
                }
                Err(error) => report.failure(path, "source", &error),
            }
            match read.load_retained_bounded(&artifact, max_bytes) {
                Ok(_) => {
                    report.verified_extractions += 1;
                    report.checked_extraction_bytes += reference.object_bytes as u64;
                }
                Err(error) => report.failure(path, "extraction", &error),
            }
        }
        report.complete = visited == page.paths.len() && page.next_after.is_none();
        if report.complete {
            report.next_after = None;
        }
        crate::service_execution::progress_verified(
            (report.verified_sources + report.verified_extractions) as u64,
        );
        Ok(report)
    }
}

impl Kernel {
    /// Attach the outer transport's cooperative check for a single Search.
    pub fn with_lexical_nomination_checkpoint(
        mut self,
        checkpoint: impl Fn() -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.lexical_nomination_checkpoint = Some(std::sync::Arc::new(checkpoint));
        self
    }

    /// Wake the existing registry-owning Verify lane after a Search nomination.
    /// The callback signals work only. It must never perform registry I/O.
    pub fn with_lexical_audit_wake(mut self, wake: impl Fn() + Send + Sync + 'static) -> Self {
        self.lexical_audit_wake = Some(std::sync::Arc::new(wake));
        self
    }

    /// Observed repair and canonical lookup times for this exact publication.
    pub fn observed_lexical_repair_times(
        &self,
    ) -> Option<(
        airk_store::current::CurrentToken,
        airk_core::identity::Sha256Digest,
        std::time::Duration,
        std::time::Duration,
    )> {
        let state = self.lexical_repair_timing.try_lock().ok()?;
        let observed = state.as_ref()?;
        Some((
            observed.publication,
            observed.settings,
            observed.repair,
            observed.replay?,
        ))
    }

    pub(crate) fn observe_lexical_replay_time(
        &self,
        query: &airk_core::SearchQuery,
        filters: &airk_core::result_page::ResultFilters,
        response: &airk_core::SearchResponse,
        elapsed: std::time::Duration,
    ) {
        use airk_core::search_execution::{RequestedMode, ServedMode};

        let [hit] = response.hits.as_slice() else {
            return;
        };
        if elapsed.is_zero()
            || response.truncated
            || hit.truncated
            || *filters != airk_core::result_page::ResultFilters::default()
            || query.path_prefix.as_deref() != Some(hit.citation.path.as_str())
            || !response.execution.as_ref().is_some_and(|execution| {
                execution.requested_mode == RequestedMode::Lexical
                    && execution.served_mode == ServedMode::Lexical
            })
        {
            return;
        }
        if let Some(publication) = response.publication.as_ref()
            && let Ok(mut state) = self.lexical_repair_timing.try_lock()
            && let Some(observed) = state.as_mut()
            && (
                publication.incarnation,
                publication.generation,
                publication.revision,
            ) == (
                observed.publication.incarnation,
                observed.publication.sequence,
                observed.publication.digest,
            )
        {
            observed.replay = Some(
                observed
                    .replay
                    .map_or(elapsed, |previous| previous.max(elapsed)),
            );
        }
    }

    /// Attach a bounded waiter to an admitted external Search only.
    pub fn with_lexical_repair_waiter(
        mut self,
        publication: airk_store::current::CurrentToken,
        deadline: std::time::Instant,
        callback: impl FnOnce(airk_store::service::collection::integrity::VerifiedLexicalRepair)
        + Send
        + 'static,
    ) -> (Self, crate::LexicalRepairReservation) {
        let reservation = crate::LexicalRepairReservation(std::sync::Arc::new(
            std::sync::Mutex::new(crate::LexicalRepairRegistration {
                publication,
                deadline,
                callback: Some(Box::new(callback)),
                waiter: None,
            }),
        ));
        self.lexical_repair_reservation = Some(reservation.clone());
        (self, reservation)
    }

    /// Replay once on the expected successor and require the verified cited span.
    pub fn replay_verified_lexical_repair(
        &self,
        notice: airk_store::service::collection::integrity::VerifiedLexicalRepair,
        original: &airk_core::SearchResponse,
        query: &airk_core::SearchQuery,
        snippet_bytes: Option<usize>,
        filters: &airk_core::result_page::ResultFilters,
    ) -> Result<Option<crate::current::SearchWithDefinitionsResponse>> {
        use sha2::{Digest, Sha256};
        let Some(old) = original.publication.as_ref() else {
            return Ok(None);
        };
        if (old.incarnation, old.generation, old.revision)
            != (
                notice.old.incarnation,
                notice.old.sequence,
                notice.old.digest,
            )
            || notice.old.incarnation != notice.new.incarnation
        {
            return Ok(None);
        }
        let mut selected = self.refresh_service_snapshot()?;
        selected.lexical_nomination_checkpoint = None;
        selected.lexical_repair_reservation = None;
        let reply = selected.search_response_with_navigation(
            query,
            crate::current::CurrentSearchMode::Lexical,
            snippet_bytes,
            filters,
        )?;
        let Some(new) = reply.evidence.publication.as_ref() else {
            return Ok(None);
        };
        if (new.incarnation, new.generation, new.revision)
            != (
                notice.new.incarnation,
                notice.new.sequence,
                notice.new.digest,
            )
        {
            return Ok(None);
        }
        for hit in &reply.evidence.hits {
            let digest = airk_core::identity::Sha256Digest::from_bytes(
                Sha256::digest(serde_json::to_vec(&hit.citation)?).into(),
            );
            if digest == notice.citation_sha256 {
                return Ok(Some(reply));
            }
        }
        Ok(None)
    }

    pub(crate) fn nominate_lexical_search_miss(
        &self,
        read: &airk_store::current::CurrentRead,
        query: &airk_core::SearchQuery,
        filters: &airk_core::result_page::ResultFilters,
        response: &airk_core::SearchResponse,
    ) -> Result<bool> {
        use airk_core::search_execution::{RequestedMode, ServedMode};
        use airk_store::service::collection::integrity::LexicalAuditCursor;
        let Some(outer) = self.lexical_nomination_checkpoint.as_ref() else {
            return Ok(false);
        };
        if self.service_selection.is_none()
            || query.path_prefix.as_ref().is_none_or(String::is_empty)
            || *filters != airk_core::result_page::ResultFilters::default()
            || !response.hits.is_empty()
            || response.truncated
            || !response.execution.as_ref().is_some_and(|execution| {
                execution.requested_mode == RequestedMode::Lexical
                    && execution.served_mode == ServedMode::Lexical
            })
        {
            return Ok(false);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(20);
        let checkpoint = || {
            outer()?;
            ensure!(
                std::time::Instant::now() < deadline,
                "lexical nomination window elapsed"
            );
            Ok(())
        };
        checkpoint()?;
        let candidate = LexicalAuditCursor::prove_exact_search_miss(read, query, checkpoint)?;
        if let Some(candidate) = candidate
            && let Ok(mut cursor) = self.lexical_audit.try_lock()
        {
            checkpoint()?;
            let accepted = if let Some(reservation) = self.lexical_repair_reservation.as_ref()
                && let Ok(mut state) = reservation.0.try_lock()
                && read.token()? == state.publication
                && let Some(callback) = state.callback.take()
            {
                state.waiter =
                    cursor.note_search_miss_with_waiter(candidate, state.deadline, callback);
                state.waiter.is_some()
            } else {
                cursor.note_search_miss(candidate)
            };
            let pending = cursor.pending_search_arm().is_some();
            drop(cursor);
            if pending && let Some(wake) = &self.lexical_audit_wake {
                wake();
            }
            return Ok(accepted);
        }
        Ok(false)
    }
    /// The actual worker owns the registry and project lease. The query path
    /// only creates an in-memory nomination.
    pub fn arm_pending_lexical_audit(
        &self,
        registry: &mut airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
    ) -> Result<()> {
        self.arm_pending_lexical_audit_at(registry, lease, None)
    }

    pub(crate) fn arm_pending_lexical_audit_at(
        &self,
        registry: &mut airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        observed_ms: Option<u64>,
    ) -> Result<()> {
        let head = self
            .lexical_audit
            .try_lock()
            .ok()
            .and_then(|cursor| cursor.pending_search_arm());
        let Some(head) = head else { return Ok(()) };
        let now = match observed_ms {
            Some(value) => value,
            None => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis()
                .try_into()?,
        };
        let disposition = registry.arm_existing_lexical_audit(lease, head, now)?;
        if let Ok(mut cursor) = self.lexical_audit.try_lock() {
            cursor.settle_search_arm(head, disposition);
        }
        Ok(())
    }

    /// Observe only an existing retained index for the native maintenance owner.
    /// Empty registrations never create an audit or initialize an index here.
    pub fn observe_service_audit_index(
        &self,
        registry: &mut airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
    ) -> Result<()> {
        self.observe_service_audit_index_inner(registry, lease, None)
    }

    pub fn observe_service_audit_index_with_limit(
        &self,
        registry: &mut airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        max_bytes: u64,
    ) -> Result<()> {
        self.observe_service_audit_index_inner(registry, lease, Some(max_bytes))
    }

    fn observe_service_audit_index_inner(
        &self,
        registry: &mut airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        max_bytes: Option<u64>,
    ) -> Result<()> {
        let collection = self
            .service_collection
            .as_ref()
            .context("audit observation requires service collection")?;
        let selected = collection.selected_store()?;
        let Some(scope) = selected.current_scope(&self.root_id(), &self.collection)? else {
            return Ok(());
        };
        let read = selected.current_read(&scope)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
            .try_into()?;
        match max_bytes {
            Some(max_bytes) => registry.observe_retained_audit_index(lease, &read, now, max_bytes),
            None => registry.observe_retained_audit_index_before_grant(lease, &read, now),
        }
    }

    /// Service-owned off-query Verify only. Ordinary diagnostics/read APIs keep
    /// their existing strict behavior and never consume the saved continuation.
    pub fn verify_service_turn(
        &self,
        registry: &airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        bound: &airk_store::service::data_scope::BoundDataRoot,
        job: airk_core::identity::Sha256Digest,
    ) -> Result<airk_store::service::collection::integrity::verify::VerifyTurn> {
        self.verify_service_turn_with_limit(registry, lease, bound, job, 64 << 20)
    }

    /// The native worker may admit one larger indivisible component after the
    /// ordinary turn refuses it, within the existing physical-audit ceiling.
    pub fn verify_service_turn_with_limit(
        &self,
        registry: &airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        bound: &airk_store::service::data_scope::BoundDataRoot,
        job: airk_core::identity::Sha256Digest,
        max_bytes: u64,
    ) -> Result<airk_store::service::collection::integrity::verify::VerifyTurn> {
        self.verify_service_turn_inner(registry, lease, bound, job, max_bytes, None, None)
    }

    pub fn begin_service_native_recovery(
        &self,
        registry: &airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        bound: &airk_store::service::data_scope::BoundDataRoot,
        identity: airk_core::service::WorkerIdentity,
        job: airk_core::identity::Sha256Digest,
    ) -> Result<airk_store::service::collection::integrity::verify::RecoveryEpoch> {
        self.service_collection
            .as_ref()
            .context("recovery requires service collection")?
            .begin_native_recovery(registry, lease, bound, identity, job)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn recover_service_native_owner(
        &self,
        registry: &mut airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        bound: &airk_store::service::data_scope::BoundDataRoot,
        identity: airk_core::service::WorkerIdentity,
        job: airk_core::identity::Sha256Digest,
        proof: &airk_store::service::collection::integrity::verify::EnabledComponentAuditProof,
    ) -> Result<()> {
        self.service_collection
            .as_ref()
            .context("recovery requires service collection")?
            .recover_native_owner(registry, lease, bound, identity, job, proof)?;
        self.retire_failed_native_owner_after_recovery(registry, proof)
    }

    pub fn verify_native_recovery_service_turn(
        &self,
        registry: &airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        bound: &airk_store::service::data_scope::BoundDataRoot,
        epoch: &airk_store::service::collection::integrity::verify::RecoveryEpoch,
        max_bytes: u64,
    ) -> Result<airk_store::service::collection::integrity::verify::VerifyTurn> {
        self.verify_service_turn_inner(
            registry,
            lease,
            bound,
            epoch.job(),
            max_bytes,
            Some(epoch),
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn verify_service_turn_inner(
        &self,
        registry: &airk_store::service::registry::ServiceRegistry,
        lease: &airk_store::service::ProjectLease,
        bound: &airk_store::service::data_scope::BoundDataRoot,
        job: airk_core::identity::Sha256Digest,
        max_bytes: u64,
        recovery: Option<&airk_store::service::collection::integrity::verify::RecoveryEpoch>,
        observed_ms: Option<u64>,
    ) -> Result<airk_store::service::collection::integrity::verify::VerifyTurn> {
        ensure!(
            (64 << 20..=512 << 20).contains(&max_bytes),
            "invalid native Verify turn allowance"
        );
        let collection = self
            .service_collection
            .as_ref()
            .context("Verify requires service collection")?;
        let owner = collection.integrity_owner(registry, lease, bound)?;
        let automatic = if recovery.is_none() {
            registry.automatic_audit_context(lease, job)?
        } else {
            None
        };
        if let Some(context) = automatic.as_ref()
            && let Ok(mut cursor) = self.lexical_audit.try_lock()
        {
            owner.check_automatic_lexical_turn(
                context,
                &mut cursor,
                |read| self.attach_source_policy_read(read),
                || {
                    crate::service_execution::checkpoint()?;
                    // A cancellation is saved before the worker hears of it.
                    ensure!(
                        !registry.cancellation_requested(job)?,
                        crate::service_execution::Canceled
                    );
                    Ok(())
                },
            )?;
            let delivery = cursor.take_verified_search_completion();
            drop(cursor);
            if let Some(delivery) = delivery {
                let notice = delivery.notice();
                if !notice.elapsed.is_zero()
                    && let Ok(mut timing) = self.lexical_repair_timing.try_lock()
                {
                    *timing = Some(crate::LexicalRepairTiming {
                        publication: notice.new,
                        settings: notice.settings_sha256,
                        repair: notice.elapsed,
                        replay: None,
                    });
                }
                delivery.notify();
            }
        }
        let selected = collection.selected_store()?;
        let mut writer = selected.lock()?;
        {
            let scope = selected
                .current_scope(&self.root_id(), &self.collection)?
                .context("Verify scope missing")?;
            let read = selected.current_read(&scope)?;
            if recovery.is_some() {
                // Exceptional recovery owns its separate continuation. Existing
                // ordinary observations and dated history remain byte-identical.
                owner.anchor_if_missing(&read)?;
            } else {
                owner.anchor(&read)?;
            }
        }
        let now = match observed_ms {
            Some(value) => value,
            None => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis()
                .try_into()?,
        };
        let turn_checkpoint = || -> Result<()> {
            crate::service_execution::checkpoint()?;
            ensure!(
                !registry.cancellation_requested(job)?,
                crate::service_execution::Canceled
            );
            Ok(())
        };
        let sql_stop: std::sync::Arc<dyn Fn() -> bool + Send + Sync> =
            std::sync::Arc::new(crate::service_execution::stop_requested);
        let mut turn = if let Some(epoch) = recovery {
            owner.verify_recovery_turn_with_stop(
                &mut writer,
                epoch,
                32,
                max_bytes,
                now,
                turn_checkpoint,
                Some(sql_stop),
            )?
        } else if let Some(context) = automatic {
            owner.verify_automatic_turn_with_stop(
                &mut writer,
                &context,
                32,
                max_bytes,
                now,
                turn_checkpoint,
                Some(sql_stop),
            )?
        } else {
            owner.verify_turn_with_stop(
                &mut writer,
                job,
                32,
                max_bytes,
                now,
                turn_checkpoint,
                Some(sql_stop),
            )?
        };
        drop(writer);
        // Charge the verifier's admitted work to the same native I/O pacing
        // grant after its read tasks drain and publication/writer exclusion ends.
        // Admission bytes are conservative work accounting, not a syscall count.
        if let Err(error) = crate::service_execution::source_bytes(turn.charged_bytes) {
            return Err(match turn.drained.take() {
                Some(drained) => error.context(drained),
                None => error,
            });
        }
        crate::service_execution::progress_verified(turn.verified_files);
        Ok(turn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn broken_git_control_exposes_its_reason_without_its_locator() {
        let error = anyhow::Error::new(
            airk_ingest::native_name_boundary::NativeNameBoundaryUnavailable::new(
                "ignore_control_git_reference",
            ),
        )
        .context("private fixture locator")
        .context(IndexFailureStage("scan_sources"));
        assert_eq!(
            indexing_failure_code(&error).as_deref(),
            Some("ignore_control_git_reference")
        );
    }

    #[test]
    fn linked_git_job_reasons_preserve_the_private_cause() {
        use airk_ingest::GitReferenceFailure;
        for (reason, expected) in [
            (GitReferenceFailure::Broken, "ignore_control_git_reference"),
            (
                GitReferenceFailure::Unsupported,
                "ignore_control_git_layout",
            ),
            (
                GitReferenceFailure::NameEquivalence,
                "ignore_control_git_name_equivalence",
            ),
            (
                GitReferenceFailure::Unreadable,
                "ignore_control_git_unreadable",
            ),
        ] {
            let error = anyhow::Error::new(std::io::Error::from_raw_os_error(32))
                .context("private fixture locator")
                .context(reason)
                .context(IndexFailureStage("scan_sources"));
            assert_eq!(indexing_failure_code(&error).as_deref(), Some(expected));
            assert!(format!("{error:#}").contains("private fixture locator"));
            assert!(error.is::<std::io::Error>());
        }
    }

    #[test]
    fn indexing_failure_codes_preserve_stage_and_safe_cause_only() {
        let error = anyhow::Error::from(std::io::Error::from_raw_os_error(32))
            .context("private source path and user name")
            .context(IndexFailureStage("read_snapshot"));
        assert_eq!(
            indexing_failure_code(&error).as_deref(),
            Some("index_read_snapshot_filesystem_error_32")
        );
        assert!(
            error.is::<std::io::Error>(),
            "diagnostic context must preserve typed recovery decisions"
        );
        let error = anyhow::anyhow!("current inventory admission exceeded")
            .context(IndexFailureStage("read_snapshot"));
        assert_eq!(
            indexing_failure_code(&error).as_deref(),
            Some("index_read_snapshot_inventory_admission_exceeded")
        );
        let error = anyhow::anyhow!("unknown private exception with source text")
            .context(IndexFailureStage("scan_sources"));
        assert_eq!(
            indexing_failure_code(&error).as_deref(),
            Some("index_scan_sources_failed")
        );
        assert_eq!(
            indexing_failure_code(&anyhow::anyhow!("unrecognized private exception")),
            None
        );
        for (prefix, code) in [
            (
                "corpus exceeds configured byte limit: ",
                "source_byte_limit_exceeded",
            ),
            (
                "extracted corpus exceeds configured byte limit: ",
                "extracted_byte_limit_exceeded",
            ),
            (
                "corpus exceeds configured file count: ",
                "source_file_limit_exceeded",
            ),
        ] {
            let error = anyhow::anyhow!("{prefix}private counts, source path and user name")
                .context(IndexFailureStage("scan_sources"));
            assert_eq!(
                indexing_failure_code(&error),
                Some(format!("index_scan_sources_{code}"))
            );
        }
        let error = serde_json::from_slice::<serde_json::Value>(b"{").unwrap_err();
        assert_eq!(
            indexing_failure_code(
                &anyhow::Error::from(error).context(IndexFailureStage("current_scope"))
            )
            .as_deref(),
            Some("index_current_scope_metadata_incomplete")
        );
    }

    #[test]
    fn retained_diagnostics_verify_both_inputs_without_live_sources_and_expire_pages() -> Result<()>
    {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("source");
        fs::create_dir(&root)?;
        for (name, content) in [
            ("a.txt", "first retained evidence"),
            ("b.txt", "second retained evidence"),
        ] {
            fs::write(root.join(name), content)?;
        }
        let kernel = Kernel::open(&root, Some(directory.path().join("state")))?;
        kernel.configure_vectors(false)?;
        kernel.index()?;

        let first = kernel.diagnose_current(None, None, 1, 1 << 20)?;
        assert!(!first.complete);
        assert_eq!(first.checked_files, 1);
        assert_eq!(first.verified_sources, 1);
        assert!(
            kernel
                .diagnose_current(None, first.next_after.as_deref(), 1, 1 << 20)
                .is_err()
        );
        fs::remove_file(root.join("a.txt"))?;
        fs::remove_file(root.join("b.txt"))?;
        let next = kernel.diagnose_current(
            Some(first.publication.token),
            first.next_after.as_deref(),
            1,
            1 << 20,
        )?;
        assert!(next.complete);
        assert_eq!(next.failed_objects, 0);
        assert_eq!(
            kernel.diagnose_current(None, None, 128, 1)?.skipped_large,
            2
        );
        assert_eq!(kernel.status()?.publication.unwrap(), first.publication);

        fs::write(root.join("a.txt"), "first retained evidence")?;
        fs::write(root.join("b.txt"), "second retained evidence")?;
        fs::write(root.join("new.txt"), "new generation")?;
        kernel.index()?;
        assert!(
            kernel
                .diagnose_current(
                    Some(first.publication.token),
                    first.next_after.as_deref(),
                    1,
                    1 << 20,
                )
                .is_err()
        );
        let current = kernel.status()?.publication.unwrap();

        let database = kernel.store.directory().join("index.sqlite3");
        let db = rusqlite::Connection::open(database)?;
        let (digest, encoding, raw_bytes, body): (Vec<u8>, u8, i64, Vec<u8>) = db.query_row(
            "SELECT p.digest,p.encoding,p.raw_bytes,p.body FROM payloads p JOIN files f ON p.digest=f.payload WHERE f.path='a.txt'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        db.execute("DELETE FROM payloads WHERE digest=?1", [&digest])?;
        let errors = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let diagnose = || {
            let observed = errors.clone();
            with_private_index_maintenance_log(
                move |error| observed.borrow_mut().push(format!("{error:#}")),
                || kernel.diagnose_current(None, None, 128, 1 << 20),
            )
        };
        let missing = diagnose()?;
        assert_eq!(missing.failed_objects, 2);
        assert!(
            missing
                .failures
                .iter()
                .all(|failure| failure.path == "a.txt" && failure.kind == "invalid")
        );
        assert!(
            errors
                .borrow()
                .iter()
                .all(|error| error.contains("index payload row is missing"))
        );
        assert_eq!(errors.borrow().len(), 2);
        errors.borrow_mut().clear();

        let wrong = vec![b'x'; usize::try_from(raw_bytes)?];
        db.execute(
            "INSERT INTO payloads(digest,encoding,raw_bytes,body) VALUES(?1,0,?2,?3)",
            rusqlite::params![digest, raw_bytes, wrong],
        )?;
        let corrupt = diagnose()?;
        assert_eq!(corrupt.failed_objects, 2);
        assert_eq!(
            serde_json::to_value(&corrupt.failures)?,
            serde_json::to_value(&missing.failures)?
        );
        assert!(
            errors
                .borrow()
                .iter()
                .all(|error| error.contains("index payload does not match its digest"))
        );
        assert_eq!(errors.borrow().len(), 2);
        assert!(!serde_json::to_string(&corrupt)?.contains("does not match its digest"));
        db.execute(
            "UPDATE payloads SET encoding=?1,body=?2 WHERE digest=?3",
            rusqlite::params![encoding, body, digest],
        )?;
        assert_eq!(diagnose()?.failed_objects, 0);
        assert_eq!(kernel.status()?.publication.unwrap(), current);
        Ok(())
    }
}

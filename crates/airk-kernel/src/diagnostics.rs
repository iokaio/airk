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

/// Stable public outcome for a sweep that failed after publication.
pub const INDEX_MAINTENANCE_ERROR_CODE: &str = "current_object_cleanup_failed";

type PrivateMaintenanceLog = std::rc::Rc<dyn Fn(&anyhow::Error)>;
thread_local! {
    static PRIVATE_MAINTENANCE_LOG: std::cell::RefCell<Option<PrivateMaintenanceLog>> =
        const { std::cell::RefCell::new(None) };
}

struct MaintenanceLogScope(Option<PrivateMaintenanceLog>);

impl Drop for MaintenanceLogScope {
    fn drop(&mut self) {
        let previous = self.0.take();
        let _ = PRIVATE_MAINTENANCE_LOG.try_with(|slot| slot.replace(previous));
    }
}

/// Bind the owner-private diagnostic sink for a synchronous index operation.
/// The sink observes raw causes only. It does not affect the operation result.
pub fn with_private_index_maintenance_log<T>(
    log: impl Fn(&anyhow::Error) + 'static,
    work: impl FnOnce() -> T,
) -> T {
    let _scope = MaintenanceLogScope(
        PRIVATE_MAINTENANCE_LOG.with(|slot| slot.replace(Some(std::rc::Rc::new(log)))),
    );
    work()
}

pub(crate) fn index_maintenance_error(error: anyhow::Error) -> String {
    if let Some(log) = PRIVATE_MAINTENANCE_LOG.with(|slot| slot.borrow().clone()) {
        log(&error);
    }
    INDEX_MAINTENANCE_ERROR_CODE.to_owned()
}

pub fn indexing_failure_code(error: &anyhow::Error) -> Option<String> {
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
        filters: &airk_core::SearchFilters,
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
            || *filters != airk_core::SearchFilters::default()
            || query.path_prefix.as_deref() != Some(hit.citation.path.as_str())
            || !response.execution.as_ref().is_some_and(|execution| {
                execution.requested_mode == RequestedMode::Lexical
                    && execution.served_mode == ServedMode::Lexical
                    && !execution.incomplete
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
        filters: &airk_core::SearchFilters,
        automatic_limit: bool,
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
        let reply = selected.search_response_with_adaptive_limit(
            query,
            crate::current::CurrentSearchMode::Lexical,
            snippet_bytes,
            filters,
            automatic_limit,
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
        filters: &airk_core::SearchFilters,
        response: &airk_core::SearchResponse,
    ) -> Result<bool> {
        use airk_core::search_execution::{RequestedMode, ServedMode};
        use airk_store::service::collection::integrity::LexicalAuditCursor;
        let Some(outer) = self.lexical_nomination_checkpoint.as_ref() else {
            return Ok(false);
        };
        if self.service_selection.is_none()
            || query.path_prefix.as_ref().is_none_or(String::is_empty)
            || *filters != airk_core::SearchFilters::default()
            || !response.hits.is_empty()
            || response.truncated
            || !response.execution.as_ref().is_some_and(|execution| {
                execution.requested_mode == RequestedMode::Lexical
                    && execution.served_mode == ServedMode::Lexical
                    && !execution.incomplete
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
            if let Some(reservation) = self.lexical_repair_reservation.as_ref()
                && let Ok(mut state) = reservation.0.try_lock()
                && read.token()? == state.publication
                && let Some(callback) = state.callback.take()
            {
                state.waiter =
                    cursor.note_search_miss_with_waiter(candidate, state.deadline, callback);
                return Ok(state.waiter.is_some());
            }
            return Ok(cursor.note_search_miss(candidate));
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
                crate::service_execution::checkpoint,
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
        let mut turn = if let Some(epoch) = recovery {
            owner.verify_recovery_turn(
                &mut writer,
                epoch,
                32,
                max_bytes,
                now,
                crate::service_execution::checkpoint,
            )?
        } else if let Some(context) = automatic {
            owner.verify_automatic_turn(
                &mut writer,
                &context,
                32,
                max_bytes,
                now,
                crate::service_execution::checkpoint,
            )?
        } else {
            owner.verify_turn(
                &mut writer,
                job,
                32,
                max_bytes,
                now,
                crate::service_execution::checkpoint,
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
        let read = kernel.current_reader()?;
        let artifact = read.artifact("a.txt")?.unwrap();
        let extraction = artifact.retained.as_ref().unwrap().object.clone();
        drop(read);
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

        let source = kernel
            .store
            .directory()
            .join("objects")
            .join("sources")
            .join(&artifact.content_hash);
        let payload = kernel
            .store
            .directory()
            .join("objects")
            .join("artifacts")
            .join(&extraction);
        fs::remove_file(&source)?;
        let missing = kernel.diagnose_current(None, None, 128, 1 << 20)?;
        assert!(
            missing
                .failures
                .iter()
                .any(|failure| failure.path == "a.txt"
                    && failure.component == "source"
                    && failure.kind == "missing")
        );
        fs::write(&payload, b"corrupt")?;
        let corrupt = kernel.diagnose_current(None, None, 128, 1 << 20)?;
        assert!(
            corrupt
                .failures
                .iter()
                .any(|failure| failure.component == "extraction" && failure.kind == "invalid")
        );
        fs::remove_file(&payload)?;
        assert!(
            kernel
                .diagnose_current(None, None, 128, 1 << 20)?
                .failures
                .iter()
                .any(|failure| failure.component == "extraction" && failure.kind == "missing")
        );
        assert_eq!(kernel.status()?.publication.unwrap(), current);
        Ok(())
    }

    #[test]
    fn diagnostic_open_preserves_an_interrupted_applying_journal() -> Result<()> {
        use crate::current::{CurrentUpdateStage, CurrentUpdater};
        use airk_store::{
            current::{ArtifactChange, CapturedInput, TransactionPhase},
            quota::Quota,
        };

        fn retained_state(
            root: &std::path::Path,
        ) -> Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>> {
            let mut files = std::collections::BTreeMap::new();
            let mut pending = vec![root.to_owned()];
            while let Some(directory) = pending.pop() {
                for entry in fs::read_dir(directory)? {
                    let entry = entry?;
                    if entry.file_type()?.is_dir() {
                        pending.push(entry.path());
                    } else {
                        files.insert(
                            entry.path().strip_prefix(root)?.to_owned(),
                            fs::read(entry.path())?,
                        );
                    }
                }
            }
            Ok(files)
        }

        let directory = tempfile::tempdir()?;
        let root = directory.path().join("source");
        let data = directory.path().join("state");
        fs::create_dir(&root)?;
        let source = root.join("alpha.txt");
        fs::write(&source, "original captured evidence\n")?;
        let kernel = Kernel::open(&root, Some(data.clone()))?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let read = kernel.current_reader()?;
        let artifact = read.artifact("alpha.txt")?.unwrap();
        let original_hash = artifact.content_hash.clone();
        drop(read);
        let scope = kernel.current_scope()?.unwrap();
        let quota = Quota::open(&data)?;
        let writer = kernel.store.lock()?;
        let reservation = kernel.publication_reservation()?;
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            CurrentUpdater {
                store: &kernel.store,
                quota: &quota,
                scope: &scope,
                writer: &writer,
                reservation: &reservation,
                configuration: None,
            }
            .apply_observed(
                &[ArtifactChange::Upsert(Box::new(CapturedInput::new(
                    artifact,
                )))],
                None,
                &mut |stage| {
                    if stage == CurrentUpdateStage::Applying {
                        panic!("injected interruption before captured journal replay");
                    }
                },
            )
        }));
        assert!(interrupted.is_err());
        drop(reservation);
        let capacity = kernel.store.current_database_capacity(&scope)?;
        let current = kernel
            .store
            .current_write(&writer, &quota, &scope, capacity)?;
        assert_eq!(current.phase()?, TransactionPhase::Applying);
        let pending = current.pending()?.unwrap();
        drop(current);
        drop(writer);
        drop(kernel);
        fs::write(&source, "changed live bytes must not enter diagnostics\n")?;
        let before = retained_state(&data)?;

        let diagnostic =
            Kernel::open_collection_for_diagnostics(&root, Some(data.clone()), "default")?;
        let error = diagnostic
            .diagnose_current(None, None, 128, 1 << 20)
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("requires writer recovery before reads"),
            "{error:#}"
        );
        assert_eq!(retained_state(&data)?, before);
        let writer = diagnostic.store.lock()?;
        let current = diagnostic
            .store
            .current_write(&writer, &quota, &scope, capacity)?;
        assert_eq!(current.phase()?, TransactionPhase::Applying);
        assert_eq!(current.pending()?.as_ref(), Some(&pending));
        drop(current);
        drop(writer);
        drop(diagnostic);

        // This journal is recoverable. Ordinary open would have replayed it,
        // while the diagnostic constructor must leave that choice explicit.
        let recovered = Kernel::open(&root, Some(data))?;
        let evidence = recovered.read_file("alpha.txt", 1, 1, 4096)?;
        assert_eq!(evidence.hits[0].text, "original captured evidence\n");
        assert_eq!(evidence.hits[0].citation.content_hash, original_hash);
        assert_eq!(
            fs::read_to_string(source)?,
            "changed live bytes must not enter diagnostics\n"
        );
        Ok(())
    }
}

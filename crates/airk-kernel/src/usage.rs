// SPDX-License-Identifier: Apache-2.0
//! Local request accounting and reports. No source or query content is persisted.
pub use airk_core::usage::*;
use airk_store::usage::{DAY_MS, RecordingHealth, UsageStore, unix_ms};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicU64, Ordering},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

static SEQUENCE: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);

pub struct RequestSpan {
    started: Instant,
    operation: UsageOperation,
    client: ClientFamily,
    store: Option<UsageStore>,
    enabled: bool,
    event_id: [u8; 16],
    disk_before: Option<u64>,
    resources: Option<crate::resources::ResourceSpan>,
    /// Unrecorded requests still share the service's process-wide counters.
    _unmeasured: Option<crate::resources::UnmeasuredWork>,
}

impl RequestSpan {
    pub fn request_id(&self) -> Option<String> {
        self.enabled.then(|| {
            self.event_id
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        })
    }
}

#[derive(Serialize)]
pub struct UsageView {
    pub policy: UsagePolicy,
    pub status: &'static str,
    pub report: UsageReport,
    pub history: Vec<UsageReport>,
    /// Partial native totals since rollup recording began (or history was cleared).
    /// Supplemental/session evidence keeps its separate daily retention window.
    pub lifetime: Option<UsageReport>,
    pub supplemental: Vec<SupplementalBucket>,
    pub price_scenario: Option<Value>,
    /// Measured exclusive intervals only; see sample counts in resources.
    pub process_cpu_us: Option<u64>,
    /// Hardware physical I/O is not inferred from process transfer counters.
    pub physical_io_bytes: Option<u64>,
    pub resources: ResourceSummary,
    pub health: RecordingHealth,
    pub process_dropped_observations: u64,
    pub notice: &'static str,
}

impl crate::Kernel {
    fn usage_directory(&self) -> std::path::PathBuf {
        self.store
            .managed_collection_directory()
            .unwrap_or(self.store.directory())
            .to_path_buf()
    }
    pub fn usage_scope(&self) -> UsageScope {
        UsageScope {
            collection: self.collection.clone(),
            root_binding: Sha256::digest(self.root_id().as_bytes()).into(),
        }
    }

    pub fn usage_policy(&self) -> Result<UsagePolicy> {
        self.require_unrestricted_read()?;
        self.recording_usage_policy()
    }

    // Internal content-free accounting must honor the actual policy even when
    // the caller cannot inspect collection-wide policy or usage aggregates.
    fn recording_usage_policy(&self) -> Result<UsagePolicy> {
        if std::env::var_os("AIRK_USAGE_MODE").is_some_and(|s| s == "disabled") {
            return Ok(UsagePolicy {
                mode: RecordingMode::Disabled,
                ..UsagePolicy::default()
            });
        }
        airk_store::usage::policy(&self.usage_directory())
    }

    pub fn configure_usage(&self, mode: RecordingMode) -> Result<UsagePolicy> {
        self.initialize()?;
        let mut policy = airk_store::usage::policy(&self.usage_directory())?;
        policy.mode = mode;
        airk_store::usage::configure(&self.usage_directory(), &policy)?;
        Ok(policy)
    }

    pub fn clear_usage(&self) -> Result<Value> {
        self.load()?;
        airk_store::usage::clear(&self.usage_directory())?;
        Ok(
            serde_json::json!({"cleared":true,"collection":self.collection,"source_files_preserved":true}),
        )
    }

    pub fn usage_feedback(&self, request_id: &str, usefulness: Usefulness) -> Result<Value> {
        airk_store::usage::validate_binding(
            &self.usage_directory(),
            &self.root_id(),
            &self.collection,
        )?;
        airk_store::usage::feedback(
            &self.usage_directory(),
            &self.usage_scope(),
            request_id,
            usefulness,
        )?;
        Ok(serde_json::json!({"recorded":true,"usefulness":usefulness}))
    }

    pub fn usage_report(&self, days: u16) -> Result<UsageView> {
        self.require_unrestricted_read()?;
        ensure!((1..=30).contains(&days), "usage report days must be 1..30");
        if self.usage_directory().exists() {
            airk_store::usage::validate_binding(
                &self.usage_directory(),
                &self.root_id(),
                &self.collection,
            )?;
        }
        let policy = self.usage_policy()?;
        let end = (unix_ms() / DAY_MS + 1) * DAY_MS;
        let start = end.saturating_sub(u64::from(days) * DAY_MS);
        let scope = self.usage_scope();
        let stored = UsageStore::read(&self.usage_directory(), &scope, start, end)?;
        let mut report = summarize(&scope, start, end, [], ByteTokenHeuristic::default())?;
        for bucket in &stored.buckets {
            report.merge(bucket)?;
        }
        report.duplicate_observations = stored.health.duplicate_observations;
        report.earliest_retained_unix_ms = stored.health.earliest_retained_unix_ms;
        let status = if policy.mode == RecordingMode::Disabled {
            "disabled"
        } else if report.calls == 0 && stored.supplemental.is_empty() {
            "empty"
        } else {
            "partial"
        };
        let mut resources = ResourceSummary::default();
        for operation in report.operations.values() {
            resources.merge(&operation.resources)?;
        }
        let process_cpu_us = resources
            .counters
            .get(&ResourceCounter::ProcessCpuUs)
            .and_then(|total| u64::try_from(total.value).ok());
        Ok(UsageView {
            policy,
            status,
            report,
            history: stored.buckets,
            lifetime: stored.lifetime,
            supplemental: stored.supplemental,
            price_scenario: None,
            process_cpu_us,
            physical_io_bytes: None,
            resources,
            health: stored.health,
            process_dropped_observations: DROPPED.load(Ordering::Relaxed),
            notice: "Local content-free daily aggregates. UTC day windows; partial-day filtering is unavailable. Unknown recording loss is not zero. Estimates describe full-source counterfactual context, not provider tokens or billed savings. Wide totals are decimal strings.",
        })
    }

    pub fn usage_span(&self, operation: UsageOperation, client: ClientFamily) -> RequestSpan {
        let started = Instant::now();
        let client = if client == ClientFamily::NativeScheduler {
            client // Attribute actual queue jobs independently of the calling editor/CLI.
        } else {
            std::env::var("AIRK_CLIENT")
                .ok()
                .map_or(client, |label| ClientFamily::from_label(&label))
        };
        let policy = self.recording_usage_policy();
        // A corrupt/unreadable policy is a dropped observation, not an implicit opt-out.
        // Only an explicit disabled policy (or environment override) bypasses accounting.
        let enabled = match &policy {
            Ok(policy) => policy.mode != RecordingMode::Disabled,
            Err(_) => true,
        };
        let store = if enabled
            && self.usage_directory().exists()
            && airk_store::usage::validate_binding(
                &self.usage_directory(),
                &self.root_id(),
                &self.collection,
            )
            .is_ok()
        {
            policy.ok().and_then(|p| {
                UsageStore::open_best_effort(&self.usage_directory(), &self.usage_scope(), &p)
                    .ok()
                    .flatten()
            })
        } else {
            None
        };
        RequestSpan {
            started,
            operation,
            client,
            store,
            enabled,
            event_id: new_event_id(),
            resources: enabled.then(crate::resources::ResourceSpan::start),
            _unmeasured: (!enabled).then(crate::resources::UnmeasuredWork::start),
            disk_before: if enabled
                && matches!(operation, UsageOperation::Index | UsageOperation::Reindex)
            {
                bounded_disk_bytes(&self.usage_directory())
            } else {
                None
            },
        }
    }

    /// Count exactly one outer adapter request, after transport serialization.
    /// Recording failure is observable locally but never changes the tool result.
    pub fn finish_usage(
        &self,
        span: RequestSpan,
        logical: Option<&Value>,
        bytes: usize,
        failed: bool,
        representation: ResponseRepresentation,
    ) {
        if !span.enabled {
            return;
        }
        let resources = span.resources.map(crate::resources::ResourceSpan::finish);
        let result = (|| -> Result<()> {
            let mut store = span.store;
            // First indexing creates managed state only after the operation succeeded.
            if store.is_none()
                && !failed
                && matches!(
                    span.operation,
                    UsageOperation::Index | UsageOperation::Reindex
                )
            {
                store = UsageStore::open_best_effort(
                    &self.usage_directory(),
                    &self.usage_scope(),
                    &self.recording_usage_policy()?,
                )?;
            }
            let Some(store) = store else {
                anyhow::bail!("usage recorder unavailable");
            };
            let generation = logical
                .and_then(|v| {
                    v.get("generation")
                        .or_else(|| v.get("evidence")?.get("generation"))
                })
                .and_then(Value::as_u64);
            let result = logical.and_then(|v| v.get("evidence")).or(logical);
            let returned_items = result
                .and_then(|v| {
                    v.get("minimal")
                        .and_then(|minimal| minimal.get("items"))
                        .or_else(|| v.get("items"))
                        .or_else(|| v.get("hits"))
                        .or_else(|| {
                            v.get("outline").filter(|value| {
                                value.as_array().is_some_and(|items| !items.is_empty())
                            })
                        })
                        .or_else(|| v.get("facts"))
                        .or_else(|| v.get("relationships"))
                        .or_else(|| v.get("paths"))
                })
                .and_then(Value::as_array)
                .map_or_else(
                    || {
                        u32::from(
                            logical.is_some()
                                && logical
                                    .and_then(|v| v.pointer("/read/status"))
                                    .is_none_or(|status| status == "content"),
                        )
                    },
                    |v| v.len().min(u32::MAX as usize) as u32,
                );
            let outcome = if failed {
                UsageOutcome::Failed
            } else if returned_items == 0 {
                UsageOutcome::Empty
            } else {
                UsageOutcome::Success
            };
            let mut event = UsageObservation {
                schema_version: USAGE_SCHEMA_VERSION,
                event_id: span.event_id,
                scope: self.usage_scope(),
                unix_ms: unix_ms(),
                generation,
                operation: span.operation,
                client: span.client,
                content_kind: ContentKind::Unknown,
                outcome,
                elapsed_us: span.started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64,
                cache: if matches!(
                    span.operation,
                    UsageOperation::Index | UsageOperation::Reindex
                ) {
                    CacheObservation::NotApplicable
                } else {
                    CacheObservation::Unknown
                },
                returned_items,
                truncated: result
                    .and_then(|v| v.get("truncated"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                response_representation: representation,
                response_utf8_bytes: if failed
                    && bytes == 0
                    && representation == ResponseRepresentation::LogicalResultJson
                {
                    None // CLI stderr is outside the logical JSON representation.
                } else {
                    Some(bytes as u64)
                },
                baseline: None,
                baseline_unavailable: None,
                index_work: None,
                resources,
            };
            if matches!(
                span.operation,
                UsageOperation::Index | UsageOperation::Reindex
            ) && let Some(value) = logical
            {
                let disk_after = bounded_disk_bytes(&self.usage_directory());
                event.index_work = Some(IndexWork {
                    indexed: value["indexed"].as_u64().unwrap_or(0),
                    reused: value["reused"].as_u64().unwrap_or(0),
                    removed: value["removed"].as_u64().unwrap_or(0),
                    skipped: value["skipped"]
                        .as_array()
                        .map_or(0, |a| a.len() as u64)
                        .saturating_add(value["skipped_truncated"].as_u64().unwrap_or(0)),
                    // A separate source-byte measurement is required; never infer avoided I/O from reuse.
                    source_bytes: value["source_bytes"].as_u64().unwrap_or(0),
                    index_disk_bytes: disk_after,
                    index_disk_growth_bytes: disk_after.zip(span.disk_before).and_then(
                        |(after, before)| {
                            i64::try_from(i128::from(after) - i128::from(before)).ok()
                        },
                    ),
                    scan_extract_us: value["scan_extract_us"].as_u64(),
                    publish_us: value["publish_us"].as_u64(),
                    metrics: IndexMetric::ALL
                        .into_iter()
                        .filter_map(|metric| {
                            value[metric.report_field()]
                                .as_u64()
                                .map(|value| (metric, value))
                        })
                        .collect(),
                });
            }
            // Count only explicit cited sources. Bound optional comparison work to small
            // retained indexes; missing comparisons remain visible in the report.
            if span.operation.returns_source_evidence()
                && !failed
                && returned_items > 0
                && let Some(value) = logical
            {
                match self.usage_baseline(value, generation, representation) {
                    Ok((baseline, kind)) => {
                        event.baseline = Some(baseline);
                        event.content_kind = kind;
                    }
                    Err(reason) => event.baseline_unavailable = Some(reason),
                }
            }
            store.record(&event)
        })();
        if result.is_err() {
            let previous = DROPPED.fetch_add(1, Ordering::Relaxed);
            if previous == 0 {
                eprintln!(
                    "AIRK local usage recording dropped an observation; retrieval is unaffected (history completeness is unknown)."
                );
            }
        }
    }

    fn usage_baseline(
        &self,
        value: &Value,
        generation: Option<u64>,
        representation: ResponseRepresentation,
    ) -> std::result::Result<(ContextBaseline, ContentKind), BaselineUnavailable> {
        use BaselineUnavailable as Missing;
        let mut sources = BTreeSet::new();
        fn citations<'a>(value: &'a Value, sources: &mut BTreeSet<(&'a str, &'a str)>) {
            match value {
                Value::Object(object) => {
                    if let Some(files) = object.get("files").and_then(Value::as_array) {
                        for file in files {
                            if let (Some(path), Some(hash)) =
                                (file["path"].as_str(), file["content_hash"].as_str())
                            {
                                sources.insert((path, hash));
                            }
                        }
                    }
                    if let Some(citation) = object.get("citation")
                        && let (Some(path), Some(hash)) =
                            (citation["path"].as_str(), citation["content_hash"].as_str())
                    {
                        sources.insert((path, hash));
                    }
                    for value in object.values() {
                        citations(value, sources);
                    }
                }
                Value::Array(array) => {
                    for value in array {
                        citations(value, sources);
                    }
                }
                _ => {}
            }
        }
        citations(value, &mut sources);
        if sources.is_empty() {
            return Err(Missing::MissingCitation);
        }
        if sources.len() > 100 {
            return Err(Missing::TooManySources);
        }
        let generation = generation.ok_or(Missing::MissingRevision)?;
        let token_value = value
            .pointer("/publication/token")
            .or_else(|| value.pointer("/read/publication/token"))
            .or_else(|| value.pointer("/evidence/publication/token"));
        let token: Option<airk_core::identity::RevisionToken> = token_value
            .map(|token| serde_json::from_value(token.clone()))
            .transpose()
            .map_err(|_| Missing::RevisionMismatch)?;
        if token.is_some_and(|token| token.generation != generation) {
            return Err(Missing::RevisionMismatch);
        }
        let token = token.ok_or(Missing::MissingRevision)?;
        let read = self
            .current_reader()
            .map_err(|_| Missing::RevisionUnavailable)?;
        if crate::current::runtime::revision(read.token().map_err(|_| Missing::MeasurementError)?)
            != token
        {
            return Err(Missing::RevisionMismatch);
        }
        let mut sizes = Vec::new();
        for (path, hash) in &sources {
            let entry = read
                .artifact(path)
                .map_err(|_| Missing::MeasurementError)?
                .ok_or(Missing::SourceUnavailable)?;
            if entry.content_hash != *hash {
                return Err(Missing::SourceMismatch);
            }
            let bytes = read
                .map_get(
                    airk_store::current::map::MapDomain::SourceMeasurement,
                    path.as_bytes(),
                )
                .map_err(|_| Missing::MeasurementError)?
                .ok_or(Missing::SourceUnavailable)?;
            let size: SourceContextSize =
                serde_json::from_slice(&bytes).map_err(|_| Missing::MeasurementError)?;
            if size.source_hash != *hash {
                return Err(Missing::SourceMismatch);
            }
            sizes.push(size);
        }
        let kinds: BTreeSet<_> = sizes.iter().map(|s| s.content_kind).collect();
        let bytes = full_source_context_bytes(&sizes, &self.collection, generation, representation)
            .map_err(|_| Missing::MeasurementError)?;
        Ok((
            ContextBaseline {
                kind: BaselineKind::FullReturnedSources,
                generation,
                representation,
                utf8_bytes: bytes,
                unique_sources: sources.len() as u32,
            },
            if kinds.len() == 1 {
                *kinds.first().unwrap_or(&ContentKind::Unknown)
            } else {
                ContentKind::Mixed
            },
        ))
    }
}

fn new_event_id() -> [u8; 16] {
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut hash = Sha256::new();
    hash.update(nanos.to_le_bytes());
    hash.update(std::process::id().to_le_bytes());
    hash.update(sequence.to_le_bytes());
    hash.finalize()[..16].try_into().expect("fixed digest size")
}

pub fn render_report(view: &UsageView, format: &str) -> Result<String> {
    match format {
        "json" => Ok(serde_json::to_string(view)?),
        "csv" => {
            let mut text = String::from(
                "operation,calls,successful,empty,failed,total_elapsed_us,returned_utf8_bytes,details_json\n",
            );
            for (operation, summary) in &view.report.operations {
                text.push_str(&format!(
                    "{},{},{},{},{},{},{},\n",
                    serde_json::to_string(operation)?.trim_matches('"'),
                    summary.calls,
                    summary.successful,
                    summary.empty,
                    summary.failed,
                    summary.total_elapsed_us,
                    summary.returned_utf8_bytes
                ));
            }
            for bucket in &view.supplemental {
                text.push_str(&format!(
                    "supplemental,,,,,,,\"{}\"\n",
                    serde_json::to_string(bucket)?.replace('"', "\"\"")
                ));
            }
            for (label, value) in [
                (
                    "report_metadata",
                    serde_json::json!({"scope":view.report.scope,"start_unix_ms":view.report.start_unix_ms,"end_unix_ms_exclusive":view.report.end_unix_ms_exclusive,"status":view.status,"policy":view.policy,"estimator":view.report.estimator_version,"heuristic":view.report.heuristic,"eligible_evidence_calls":view.report.eligible_evidence_calls,"missing_baseline_calls":view.report.missing_baseline_calls,"mismatched_baseline_calls":view.report.mismatched_baseline_calls,"baseline_unavailable":view.report.baseline_unavailable,"notice":view.notice}),
                ),
                (
                    "comparisons",
                    serde_json::to_value(&view.report.comparisons)?,
                ),
                ("recording_health", serde_json::to_value(&view.health)?),
                ("lifetime_native", serde_json::to_value(&view.lifetime)?),
            ] {
                text.push_str(&format!(
                    "{label},,,,,,,\"{}\"\n",
                    serde_json::to_string(&value)?.replace('"', "\"\"")
                ));
            }
            text.push_str(&format!(
                "resources,,,,,,,\"{}\"\n",
                serde_json::to_string(&view.resources)?.replace('"', "\"\"")
            ));
            if let Some(scenario) = &view.price_scenario {
                text.push_str(&format!(
                    "price_scenario,,,,,,,\"{}\"\n",
                    serde_json::to_string(scenario)?.replace('"', "\"\"")
                ));
            }
            Ok(text)
        }
        "markdown" => {
            let mut text = format!(
                "# AIRK local usage: {}\n\nStatus: {}. Calls: {}.\n\n{}\n\n| Operation | Calls | Errors | Returned bytes |\n|---|---:|---:|---:|\n",
                view.report.scope.collection, view.status, view.report.calls, view.notice
            );
            for (operation, summary) in &view.report.operations {
                text.push_str(&format!(
                    "| {} | {} | {} | {} |\n",
                    serde_json::to_string(operation)?.trim_matches('"'),
                    summary.calls,
                    summary.failed,
                    summary.returned_utf8_bytes
                ));
            }
            let compared = view
                .report
                .comparisons
                .get(&BaselineKind::FullReturnedSources)
                .map_or(0, |c| c.compared_calls);
            text.push_str(&format!("\nComparison coverage: {} of {} eligible evidence requests; {} unavailable. {} calls excluded from estimation.\n", compared, view.report.eligible_evidence_calls, view.report.missing_baseline_calls + view.report.mismatched_baseline_calls, view.report.excluded_from_estimation_calls));
            for (reason, count) in &view.report.baseline_unavailable {
                text.push_str(&format!(
                    "\nUnavailable baseline: {} — {} requests.\n",
                    serde_json::to_string(reason)?,
                    count
                ));
            }
            for (kind, comparison) in &view.report.comparisons {
                text.push_str(&format!("\n{} counterfactual: {} nominal tokens of context reduction (signed; {} compared calls).\n", serde_json::to_string(kind)?, comparison.token_estimate.nominal_reduction, comparison.compared_calls));
            }
            if let Some(lifetime) = &view.lifetime {
                text.push_str(&format!("\nSince rollup recording began (UTC milliseconds {}): {} recorded AIRK calls. Partial native history; excludes earlier activity and imported sessions. Clearing history resets this total.\n", lifetime.start_unix_ms, lifetime.calls));
            }
            text.push_str(&format!("\nProcess resources: {} sampled intervals, {} overlapping intervals excluded from counter attribution; peak process RSS: {:?} bytes. Process deltas include background threads. OS storage bytes and transfer bytes are distinct; hardware physical I/O remains unknown.\n", view.resources.intervals, view.resources.overlapped_intervals, view.resources.peak_rss_bytes));
            for (counter, total) in &view.resources.counters {
                text.push_str(&format!(
                    "\n{:?}: {} across {} measured intervals.\n",
                    counter, total.value, total.samples
                ));
            }
            for bucket in &view.supplemental {
                for summary in &bucket.summaries {
                    text.push_str(&format!("\nSupplemental UTC day {}: {:?}, {:?}, {} context pairs; {} signed tokenizer tokens of reduction ({} tokenizer pairs); {} supplied sessions and {} paired tasks. Not included in AIRK request totals.\n", bucket.day, summary.stratum.provenance, summary.stratum.content_kind, summary.context_pairs, summary.token_reduction, summary.tokenizer_pairs, summary.sessions.sessions, summary.paired_with_airk.sessions));
                }
            }
            if let Some(scenario) = &view.price_scenario {
                text.push_str(&format!("\nExplicit input-price scenario (hypothetical equivalents, not billed savings):\n\n```json\n{}\n```\n", serde_json::to_string_pretty(scenario)?));
            }
            Ok(text)
        }
        _ => anyhow::bail!("usage format must be json, csv or markdown"),
    }
}

/// Reads are bounded even if a file grows between metadata lookup and reading.
pub fn read_usage_input(path: &std::path::Path, maximum: usize) -> Result<Vec<u8>> {
    airk_ingest::read_protected_path(&std::path::absolute(path)?, maximum, false)
}

/// Logical managed index sizes, not physical disk allocation or bytes actually read.
/// Partial, linked, inaccessible or slow inventories remain unknown.
fn bounded_disk_bytes(directory: &std::path::Path) -> Option<u64> {
    if !directory.exists() {
        return Some(0);
    }
    let started = Instant::now();
    let mut pending = vec![directory.to_path_buf()];
    let mut total = 0u64;
    let mut count = 0usize;
    while let Some(directory) = pending.pop() {
        if std::fs::symlink_metadata(&directory)
            .ok()?
            .file_type()
            .is_symlink()
        {
            return None;
        }
        for entry in std::fs::read_dir(directory).ok()? {
            count += 1;
            if count > 10_000 || started.elapsed().as_millis() > 50 {
                return None;
            }
            let entry = entry.ok()?;
            let name = entry.file_name();
            // Usage has its own budget; exclude its files and transient locks from index cost.
            if name.to_string_lossy().starts_with("usage")
                || name.to_string_lossy().ends_with(".lock")
            {
                continue;
            }
            let kind = entry.file_type().ok()?;
            if kind.is_symlink() {
                return None;
            }
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                total = total.checked_add(entry.metadata().ok()?.len())?;
            }
        }
    }
    Some(total)
}

pub struct CalibrationRequest<'a> {
    pub tokenizer: &'a std::path::Path,
    pub baseline: &'a std::path::Path,
    pub returned: &'a std::path::Path,
    pub generation: u64,
    pub content_kind: ContentKind,
    pub record: bool,
}

// Service calibration always uses the direct helper, even when Cargo feature
// unification also compiles native transformer tokenization into this process.
enum CalibrationTokenizer {
    Shared(crate::remote_tokenization::LocalTokenizer),
    #[cfg(feature = "local-inference")]
    Local(crate::tokenization::LocalTokenizer),
}
impl CalibrationTokenizer {
    #[cfg(test)]
    fn open(shared: bool, path: &std::path::Path) -> Result<Self> {
        #[cfg(feature = "local-inference")]
        if !shared {
            return Ok(Self::Local(crate::tokenization::LocalTokenizer::open(
                path,
            )?));
        }
        #[cfg(not(feature = "local-inference"))]
        let _ = shared;
        Ok(Self::Shared(
            crate::remote_tokenization::LocalTokenizer::open(path)?,
        ))
    }

    fn open_captured(shared: bool, path: &std::path::Path, bytes: Vec<u8>) -> Result<Self> {
        #[cfg(feature = "local-inference")]
        if !shared {
            return Ok(Self::Local(
                crate::tokenization::LocalTokenizer::open_captured(path, bytes)?,
            ));
        }
        #[cfg(not(feature = "local-inference"))]
        let _ = shared;
        Ok(Self::Shared(
            crate::remote_tokenization::LocalTokenizer::open_captured(path, bytes, None)?,
        ))
    }
    fn identity(&self) -> &TokenizerIdentity {
        match self {
            Self::Shared(tokenizer) => tokenizer.identity(),
            #[cfg(feature = "local-inference")]
            Self::Local(tokenizer) => tokenizer.identity(),
        }
    }
    fn count(&self, text: &str) -> Result<u64> {
        match self {
            Self::Shared(tokenizer) => tokenizer.count(text),
            #[cfg(feature = "local-inference")]
            Self::Local(tokenizer) => tokenizer.count(text),
        }
    }
    fn description(&self) -> Value {
        match self {
            Self::Shared(tokenizer) => tokenizer.description(),
            #[cfg(feature = "local-inference")]
            Self::Local(tokenizer) => tokenizer.description(),
        }
    }
}

impl crate::Kernel {
    pub fn usage_import(&self, event: &SupplementalMeasurement) -> Result<Value> {
        ensure!(
            event.provenance != MeasurementProvenance::LocalTokenizer,
            "local-tokenizer provenance requires usage calibrate"
        );
        self.save_supplement(event)
    }

    fn save_supplement(&self, event: &SupplementalMeasurement) -> Result<Value> {
        event.validate()?;
        let policy = self.usage_policy()?;
        ensure!(
            policy.mode != RecordingMode::Disabled,
            "usage recording is disabled"
        );
        airk_store::usage::validate_binding(
            &self.usage_directory(),
            &self.root_id(),
            &self.collection,
        )?;
        let store = UsageStore::open(&self.usage_directory(), &self.usage_scope(), &policy)?
            .ok_or_else(|| anyhow::anyhow!("usage recording is disabled"))?;
        let recorded = store.record_supplement(event)?;
        Ok(
            serde_json::json!({"recorded":recorded,"duplicate":!recorded,"scope":self.usage_scope(),"provenance":event.provenance,"airk_request_count_changed":false}),
        )
    }

    pub fn usage_calibrate(&self, request: CalibrationRequest<'_>) -> Result<Value> {
        self.usage_calibrate_inner(request, None)
    }
    pub fn usage_calibrate_verified(
        &self,
        request: CalibrationRequest<'_>,
        hashes: [airk_core::identity::Sha256Digest; 3],
    ) -> Result<Value> {
        ensure!(
            self.store.shared_model_runtime().is_some(),
            "service calibration binding required"
        );
        self.usage_calibrate_inner(request, Some(hashes))
    }
    fn usage_calibrate_inner(
        &self,
        request: CalibrationRequest<'_>,
        hashes: Option<[airk_core::identity::Sha256Digest; 3]>,
    ) -> Result<Value> {
        // Opt-out prohibits persistence, not an explicitly requested transient calculation.
        if request.record {
            ensure!(
                self.usage_policy()?.mode != RecordingMode::Disabled,
                "usage recording is disabled"
            );
        }
        let baseline = String::from_utf8(self.capture_source_input(request.baseline, 262_144)?)?;
        let returned = String::from_utf8(self.capture_source_input(request.returned, 262_144)?)?;
        let (tokenizer_path, tokenizer_definition) =
            self.capture_source_input_with_path(request.tokenizer, 1_048_576)?;
        if serde_json::from_slice::<Value>(&tokenizer_definition)?["schema"].as_u64() == Some(2) {
            self.require_source_policy_directory_capture_path(
                tokenizer_path
                    .parent()
                    .context("tokenizer definition has no parent")?,
            )?;
        }
        if let Some(hashes) = hashes {
            ensure!(
                airk_core::identity::Sha256Digest::from_bytes(
                    Sha256::digest(baseline.as_bytes()).into()
                ) == hashes[1]
                    && airk_core::identity::Sha256Digest::from_bytes(
                        Sha256::digest(returned.as_bytes()).into()
                    ) == hashes[2],
                "selected calibration samples changed before execution"
            );
        }
        let tokenizer = if let Some(hashes) = hashes {
            CalibrationTokenizer::Shared(crate::remote_tokenization::LocalTokenizer::open_captured(
                &tokenizer_path,
                tokenizer_definition,
                Some(hashes[0]),
            )?)
        } else {
            CalibrationTokenizer::open_captured(
                self.store.shared_model_runtime().is_some(),
                &tokenizer_path,
                tokenizer_definition,
            )?
        };
        // The explicit inputs are logical JSON results; framing cannot be silently mixed.
        let _: Value = serde_json::from_str(&baseline)?;
        let _: Value = serde_json::from_str(&returned)?;
        let measurement = SupplementalMeasurement {
            airk_request_ids: Vec::new(),
            schema_version: 1,
            event_id: new_event_id()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            unix_ms: unix_ms(),
            client: ClientFamily::Cli,
            content_kind: request.content_kind,
            provenance: MeasurementProvenance::LocalTokenizer,
            context: Some(ContextMeasurement {
                baseline_kind: BaselineKind::UserSupplied,
                generation: request.generation,
                representation: ResponseRepresentation::LogicalResultJson,
                baseline_utf8_bytes: baseline.len() as u64,
                returned_utf8_bytes: returned.len() as u64,
                tokens: Some(TokenMeasurement {
                    tokenizer: tokenizer.identity().clone(),
                    baseline_tokens: tokenizer.count(&baseline)?,
                    returned_tokens: tokenizer.count(&returned)?,
                }),
            }),
            session: None,
            paired_task: None,
        };
        let mut summary = SupplementSummary::new(&measurement);
        summary.observe(&measurement)?;
        let recording = if request.record {
            Some(self.save_supplement(&measurement)?)
        } else {
            None
        };
        Ok(
            serde_json::json!({"summary":summary,"recording":recording,"tokenization":tokenizer.description(),"notice":if hashes.is_some() {
                "Exact local-tokenizer counts for explicit logical JSON samples. Provider framing and same-generation comparability need independent verification. Usage records retain no sample text; durable configuration requests retain exact file selectors and hashes. This is not provider token usage."
            } else { "Exact counts for the digest-bound local tokenizer and explicit framing, with truncation and padding disabled. User-supplied logical JSON samples; same-generation comparability and provider framing compatibility require independent verification. No source text or sample hash is retained. This is not provider token usage." }}),
        )
    }

    pub fn usage_report_with_price(
        &self,
        days: u16,
        scenario: &PriceScenario,
    ) -> Result<UsageView> {
        scenario.validate()?;
        let mut view = self.usage_report(days)?;
        let mut contexts = Vec::new();
        if scenario.context_assumes_uncached {
            for (kind, comparison) in &view.report.comparisons {
                contexts.push(serde_json::json!({"baseline_kind":kind,"provenance":"airk_observed_bytes","estimator":view.report.estimator_version,"compared_pairs":comparison.compared_calls,"nominal_input_cost_equivalent":scenario.input_equivalent(comparison.token_estimate.nominal_reduction,false)?,"assumption_low":scenario.input_equivalent(comparison.token_estimate.assumption_low,false)?,"assumption_high":scenario.input_equivalent(comparison.token_estimate.assumption_high,false)?}));
            }
        }
        let mut sessions = Vec::new();
        let mut paired_costs = Vec::new();
        for bucket in &view.supplemental {
            for summary in &bucket.summaries {
                if scenario.context_assumes_uncached && summary.context_pairs > 0 {
                    let exact = summary.tokenizer_pairs == summary.context_pairs;
                    let tokens = if exact {
                        summary.token_reduction
                    } else {
                        summary.byte_heuristic.nominal_reduction
                    };
                    contexts.push(serde_json::json!({"day":bucket.day,"stratum":summary.stratum,"compared_pairs":summary.context_pairs,"estimator":if exact {"supplied_tokenizer_counts"} else {"utf8-byte-assumptions/1"},"nominal_input_cost_equivalent":scenario.input_equivalent(tokens,false)?}));
                }
                for (kind, session) in [
                    ("client_session", &summary.sessions),
                    ("paired_with_airk", &summary.paired_with_airk),
                    ("paired_without_airk", &summary.paired_without_airk),
                ] {
                    if session.sessions == 0 {
                        continue;
                    }
                    let classified = session.cache_classified_input_tokens;
                    let uncached = classified.saturating_sub(session.cached_input_tokens);
                    // Unknown cache splits are deliberately excluded instead of assuming zero cached tokens.
                    sessions.push(serde_json::json!({"day":bucket.day,"stratum":summary.stratum,"kind":kind,"sessions":session.sessions,"cache_classified_sessions":session.cached_input_measured_sessions,"uncached_input_equivalent":if session.cached_input_measured_sessions == 0 { None } else { scenario.input_equivalent(i128::try_from(uncached)?,false)? },"cached_input_equivalent":if session.cached_input_measured_sessions == 0 { None } else { scenario.input_equivalent(i128::try_from(session.cached_input_tokens)?,true)? },"output_equivalent":if session.output_measured_sessions == 0 { None } else { scenario.output_equivalent(i128::try_from(session.output_tokens)?)? },"output_measured_sessions":session.output_measured_sessions,"unpriced_input_tokens_unknown_cache_split":session.input_tokens.saturating_sub(classified).to_string(),"sessions_without_input_counts":session.sessions-session.input_measured_sessions}));
                }
                let a = &summary.paired_with_airk;
                let b = &summary.paired_without_airk;
                if a.sessions > 0 && a.sessions == b.sessions {
                    let inputs = a.cached_input_measured_sessions == a.sessions
                        && b.cached_input_measured_sessions == b.sessions;
                    let outputs = a.output_measured_sessions == a.sessions
                        && b.output_measured_sessions == b.sessions;
                    let difference = |before: u128, after: u128| -> Result<i128> {
                        Ok(i128::try_from(before)? - i128::try_from(after)?)
                    };
                    paired_costs.push(serde_json::json!({"day":bucket.day,"stratum":summary.stratum,"pairs":a.sessions,"quality":summary.paired_quality,
                        "uncached_input_reduction":if inputs { scenario.input_equivalent(difference(b.input_tokens.checked_sub(b.cached_input_tokens).context("invalid cached input total")?,a.input_tokens.checked_sub(a.cached_input_tokens).context("invalid cached input total")?)?,false)? } else { None },
                        "cached_input_reduction":if inputs { scenario.input_equivalent(difference(b.cached_input_tokens,a.cached_input_tokens)?,true)? } else { None },
                        "output_reduction":if outputs { scenario.output_equivalent(difference(b.output_tokens,a.output_tokens)?)? } else { None }}));
                }
            }
        }
        view.price_scenario = Some(
            serde_json::json!({"provenance":"user_supplied_scenario","scenario":scenario,"context_equivalents":contexts,"session_input_equivalents":sessions,"paired_cost_equivalents":paired_costs,"estimated_bill_savings":null,"notice":"Hypothetical cost equivalents at explicitly supplied rates. No model compatibility, provider bill or causal savings are inferred. Paired differences require complete measurements for both sides. Output equivalents require supplied output counts and an explicit output rate. Context equivalents assume every context token is uncached only when explicitly enabled."}),
        );
        Ok(view)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ByteBpeDefinition {
    schema: u32,
    model_revision_sha256: String,
    /// Ranked merges of hexadecimal byte strings; the 256 byte symbols are implicit.
    merges: Vec<[String; 2]>,
}

pub(crate) struct LocalByteBpe {
    pub(crate) identity: TokenizerIdentity,
    ranks: std::collections::BTreeMap<(Vec<u8>, Vec<u8>), usize>,
}

/// Opaque offline tokenizer adapter for the dedicated embedding executable.
pub struct OfflineTokenizer(crate::tokenization::LocalTokenizer);

impl OfflineTokenizer {
    pub fn open(path: &std::path::Path) -> Result<Self> {
        Ok(Self(crate::tokenization::LocalTokenizer::open(path)?))
    }
    pub fn identity(&self) -> &TokenizerIdentity {
        self.0.identity()
    }
    pub fn count(&self, text: &str) -> Result<u64> {
        self.0.count(text)
    }
    pub fn description(&self) -> Value {
        self.0.description()
    }
}

impl LocalByteBpe {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self> {
        let definition: ByteBpeDefinition = serde_json::from_slice(bytes)?;
        ensure!(
            definition.schema == 1 && definition.merges.len() <= 8192,
            "unsupported or oversized byte-BPE definition"
        );
        validate_hex(&definition.model_revision_sha256, 32)?;
        let mut known: BTreeSet<Vec<u8>> = (0..=255).map(|b| vec![b]).collect();
        let mut ranks = std::collections::BTreeMap::new();
        for (rank, pair) in definition.merges.iter().enumerate() {
            let decode = |hex: &str| -> Result<Vec<u8>> {
                ensure!(
                    !hex.is_empty() && hex.len() <= 512 && hex.len().is_multiple_of(2),
                    "invalid BPE symbol length"
                );
                validate_hex(hex, hex.len() / 2)?;
                (0..hex.len())
                    .step_by(2)
                    .map(|i| Ok(u8::from_str_radix(&hex[i..i + 2], 16)?))
                    .collect()
            };
            let left = decode(&pair[0])?;
            let right = decode(&pair[1])?;
            ensure!(
                left.len() + right.len() <= 256 && known.contains(&left) && known.contains(&right),
                "BPE merge must combine prior symbols into at most 256 bytes"
            );
            let merged = [left.as_slice(), right.as_slice()].concat();
            ensure!(
                ranks.insert((left, right), rank).is_none(),
                "duplicate BPE merge"
            );
            known.insert(merged);
        }
        Ok(Self {
            identity: TokenizerIdentity {
                algorithm: TokenizerAlgorithm::Utf8ByteBpeV1,
                definition_sha256: Sha256::digest(bytes)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect(),
                model_revision_sha256: definition.model_revision_sha256.to_ascii_lowercase(),
            },
            ranks,
        })
    }

    pub(crate) fn count(&self, text: &str) -> Result<u64> {
        use std::{cmp::Reverse, collections::BinaryHeap};
        ensure!(text.len() <= 262_144, "tokenizer text exceeds bound");
        let mut symbols: Vec<Vec<u8>> = text.bytes().map(|b| vec![b]).collect();
        let length = symbols.len();
        let mut next: Vec<usize> = (1..=length).collect();
        let mut previous: Vec<usize> = (0..length)
            .map(|i| i.checked_sub(1).unwrap_or(length))
            .collect();
        let mut versions = vec![0u32; length];
        let mut queue = BinaryHeap::new();
        let rank =
            |left: &[u8], right: &[u8]| self.ranks.get(&(left.to_vec(), right.to_vec())).copied();
        for left in 0..length.saturating_sub(1) {
            if let Some(rank) = rank(&symbols[left], &symbols[left + 1]) {
                queue.push(Reverse((rank, left, 0u32, left + 1, 0u32)));
            }
        }
        let mut count = length as u64;
        while let Some(Reverse((_, left, left_version, right, right_version))) = queue.pop() {
            if versions[left] != left_version
                || versions[right] != right_version
                || next[left] != right
                || symbols[left].is_empty()
                || symbols[right].is_empty()
            {
                continue;
            }
            let right_bytes = std::mem::take(&mut symbols[right]);
            symbols[left].extend(right_bytes);
            versions[left] += 1;
            versions[right] += 1;
            next[left] = next[right];
            if next[left] < length {
                previous[next[left]] = left;
            }
            count -= 1;
            for candidate in [previous[left], left] {
                if candidate < length && next[candidate] < length {
                    let right = next[candidate];
                    if let Some(rank) = rank(&symbols[candidate], &symbols[right]) {
                        queue.push(Reverse((
                            rank,
                            candidate,
                            versions[candidate],
                            right,
                            versions[right],
                        )));
                    }
                }
            }
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_read_recording_honors_enabled_and_disabled_policies() -> Result<()> {
        use airk_core::{identity::Incarnation, index_catalog::*, scoped_reads::SourceDescriptor};
        let root = tempfile::tempdir()?;
        let kernel = crate::Kernel::open(root.path(), None)?;
        kernel.configure_vectors(false)?;
        kernel.configure_usage(RecordingMode::AggregatesOnly)?;
        let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
        let index = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
        let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
        let scoped = kernel.with_selection_reads(crate::scoped_reads::SelectionReadAuthority {
            schema: 1,
            backing: airk_core::service::ProjectRegistration::new(
                kernel.root_id(),
                kernel.data_root.to_str().unwrap().into(),
                kernel.collection.clone(),
            )?
            .binding,
            index_id: index,
            project_ids: vec![project],
            selection: airk_core::scoped_reads::SelectionScopeRef {
                owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
                grant_nonce: airk_core::identity::Incarnation::from_bytes([10; 16]),
                service_instance: airk_core::identity::Incarnation::from_bytes([11; 16]),
                scope_identity: airk_core::identity::Sha256Digest::from_bytes([12; 32]),
                catalog_revision: airk_core::index_catalog::CatalogRevision::try_from(5_u64)
                    .unwrap(),
            },
            atoms: vec![ScopeAtom {
                source_root_id: source,
                kind: PathScope::Subtree,
                path: "public".into(),
            }]
            .into_iter()
            .map(|atom| (project, atom))
            .collect(),
            sources: vec![SourceDescriptor {
                source_root_id: source,
                original_root: kernel.root_id(),
            }],
            membership_revisions: vec![(
                project,
                airk_core::index_catalog::CatalogRevision::INITIAL,
            )],
            source_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        })?;
        let environment_disabled =
            std::env::var_os("AIRK_USAGE_MODE").is_some_and(|mode| mode == "disabled");
        for mode in [RecordingMode::AggregatesOnly, RecordingMode::Disabled] {
            kernel.configure_usage(mode)?;
            let expected_enabled = mode != RecordingMode::Disabled && !environment_disabled;
            assert_eq!(
                scoped.recording_usage_policy()?.mode,
                if environment_disabled {
                    RecordingMode::Disabled
                } else {
                    mode
                }
            );
            assert!(
                scoped
                    .usage_policy()
                    .unwrap_err()
                    .is::<airk_core::scoped_reads::ScopeReadRefused>()
            );
            assert!(scoped.usage_report(30).is_err());
            let before = kernel.usage_report(30)?.report.calls;
            let span = scoped.usage_span(UsageOperation::ListFiles, ClientFamily::Cli);
            assert_eq!(span.enabled, expected_enabled);
            assert_eq!(
                span.store.is_some(),
                expected_enabled,
                "scoped policy refusal must not masquerade as recorder failure"
            );
            assert_eq!(span.request_id().is_some(), expected_enabled);
            let response = scoped.list_files("", 10, 4096)?;
            let logical = serde_json::to_value(response)?;
            let bytes = serde_json::to_vec(&logical)?.len();
            scoped.finish_usage(
                span,
                Some(&logical),
                bytes,
                false,
                ResponseRepresentation::LogicalResultJson,
            );
            assert_eq!(
                kernel.usage_report(30)?.report.calls,
                before + u64::from(expected_enabled)
            );
        }
        Ok(())
    }

    fn strict_span(
        kernel: &crate::Kernel,
        operation: UsageOperation,
        client: ClientFamily,
    ) -> Result<RequestSpan> {
        let mut span = kernel.usage_span(operation, client);
        // Exact payload assertions use the strict store path. Integration tests
        // separately exercise real best-effort admission and visible recording loss.
        span.store = UsageStore::open(
            kernel.store.directory(),
            &kernel.usage_scope(),
            &kernel.usage_policy()?,
        )?;
        assert!(span.enabled && span.store.is_some());
        Ok(span)
    }

    #[test]
    fn minimal_file_bindings_use_authenticated_source_baselines() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("one.rs"), "fn alpha() {}\nfn beta() {}\n")?;
        let kernel = crate::Kernel::open(root.path(), None)?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let response = kernel.outline_conditional_page(
            "one.rs",
            100,
            65536,
            &Default::default(),
            &airk_core::discovery::DiscoveryOptions {
                minimal: true,
                ..Default::default()
            },
        )?;
        let mut value = serde_json::to_value(response.content.unwrap())?;
        let generation = value["generation"].as_u64();
        let (baseline, _) = kernel
            .usage_baseline(
                &value,
                generation,
                ResponseRepresentation::McpToolResultJson,
            )
            .map_err(|reason| anyhow::anyhow!("{reason:?}"))?;
        assert_eq!(baseline.unique_sources, 1);
        let file = value["minimal"]["files"][0].clone();
        value["minimal"]["files"].as_array_mut().unwrap().push(file);
        let (deduplicated, _) = kernel
            .usage_baseline(
                &value,
                generation,
                ResponseRepresentation::McpToolResultJson,
            )
            .map_err(|reason| anyhow::anyhow!("{reason:?}"))?;
        assert_eq!(deduplicated.utf8_bytes, baseline.utf8_bytes);
        value["minimal"]["files"][0]["content_hash"] = "b".repeat(64).into();
        assert!(matches!(
            kernel.usage_baseline(
                &value,
                generation,
                ResponseRepresentation::McpToolResultJson
            ),
            Err(BaselineUnavailable::SourceMismatch)
        ));
        Ok(())
    }

    #[test]
    fn source_measurements_are_small_and_refuse_invalid_retained_bytes() -> Result<()> {
        use airk_store::current::map::MapDomain;
        let source_text = format!("authenticate {}", "p".repeat(4083));
        let source_hash = format!("{:x}", Sha256::digest(source_text.as_bytes()));
        for files in [16, 256] {
            let root = airk_ipc::test_support::PrivateTempDir::outside_checkout()?;
            let data = tempfile::tempdir()?;
            for index in 0..files {
                std::fs::write(
                    root.path().join(format!("file{index:03}.txt")),
                    &source_text,
                )?;
            }
            let kernel = crate::Kernel::open(root.path(), Some(data.path().into()))?;
            kernel.configure_vectors(false)?;
            kernel.index()?;
            let read = kernel.current_reader()?;
            let raw = read
                .map_get(MapDomain::SourceMeasurement, b"file000.txt")?
                .context("source measurement missing")?;
            assert!(raw.len() < 1024);
            let size: SourceContextSize = serde_json::from_slice(&raw)?;
            assert_eq!(size.source_hash, source_hash);
            let generation = read.head().sequence;
            drop(read);

            let response = kernel.read_file("file000.txt", 1, 1, 16)?;
            assert_eq!(response.hits[0].text, &source_text[..16]);
            let value = serde_json::to_value(&response)?;
            let representation = ResponseRepresentation::LogicalResultJson;
            let (before, _) = kernel
                .usage_baseline(&value, Some(generation), representation)
                .map_err(|reason| {
                    anyhow::anyhow!("baseline refused original measurement: {reason:?}")
                })?;
            assert_eq!(before.unique_sources, 1);

            let db = rusqlite::Connection::open_with_flags(
                kernel.store.directory().join("index.sqlite3"),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
            )?;
            assert_eq!(
                db.execute(
                    "UPDATE resources SET body=x'00' WHERE key=?1",
                    ["source-measurement/file000.txt"]
                )?,
                1
            );
            assert!(matches!(
                kernel.usage_baseline(&value, Some(generation), representation),
                Err(airk_core::usage::BaselineUnavailable::MeasurementError)
            ));
            let after = kernel.read_file("file000.txt", 1, 1, 16)?;
            assert_eq!(serde_json::to_value(&after)?, value);
        }
        Ok(())
    }

    #[test]
    fn source_measurements_match_full_json_with_escaping_documents_and_duplicate_citations()
    -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(
            root.path().join("memo.md"),
            "# Original fixture\nQuotes: \"sample\" \\ slash\nUnicode: 雪\n".repeat(300),
        )?;
        let kernel = crate::Kernel::open(root.path(), None)?;
        kernel.index()?;
        let read = kernel.current_reader()?;
        let artifact = kernel.current_artifact(&read, "memo.md", false)?;
        let mut hits: Vec<_> = artifact
            .chunks
            .iter()
            .map(|chunk| airk_core::Hit {
                citation: airk_core::Citation {
                    path: artifact.path.clone(),
                    content_hash: artifact.content_hash.clone(),
                    start_line: chunk.start_line,
                    end_line: chunk.end_line,
                    location: chunk.location.clone(),
                },
                text: chunk.text.clone(),
                truncated: false,
            })
            .collect();
        let baseline = airk_core::SearchResponse {
            execution: None,
            publication: None,
            semantic_readiness: None,
            discovery_readiness: None,
            generation: read.head().sequence,
            collection: read.head().scope.collection.clone(),
            hits: hits.clone(),
            truncated: false,
        };
        let text = serde_json::to_string(&baseline)?;
        let mut response = kernel.read_file("memo.md", 1, 2, 500)?;
        response.hits.push(response.hits[0].clone());
        let value = serde_json::to_value(response)?;
        for representation in [
            ResponseRepresentation::LogicalResultJson,
            ResponseRepresentation::McpToolResultJson,
        ] {
            let (measured, kind) = kernel
                .usage_baseline(&value, Some(read.head().sequence), representation)
                .map_err(|reason| anyhow::anyhow!("{reason:?}"))?;
            let expected = match representation {
                ResponseRepresentation::LogicalResultJson => text.len(),
                ResponseRepresentation::McpToolResultJson => serde_json::to_vec(
                    &serde_json::json!({"content":[{"type":"text","text":text}],"isError":false}),
                )?
                .len(),
            };
            assert_eq!(measured.utf8_bytes, expected as u64);
            assert_eq!(measured.unique_sources, 1);
            assert_eq!(kind, ContentKind::Markdown);
            // Extracted document locations and nested escaping use the same
            // measured framing without treating compressed source bytes as text.
            let mut document = artifact.clone();
            document.extraction_method = "docx".into();
            document.chunks[0].location = airk_core::DocumentLocation::Block { number: 1 };
            hits[0].citation.location = document.chunks[0].location.clone();
            let doc_baseline = airk_core::SearchResponse {
                hits: hits.clone(),
                ..baseline.clone()
            };
            let doc_text = serde_json::to_string(&doc_baseline)?;
            let expected = match representation {
                ResponseRepresentation::LogicalResultJson => doc_text.len(),
                ResponseRepresentation::McpToolResultJson => serde_json::to_vec(&serde_json::json!({"content":[{"type":"text","text":doc_text}],"isError":false}))?.len(),
            };
            assert_eq!(
                full_source_context_bytes(
                    &[SourceContextSize::measure(&document)?],
                    &read.head().scope.collection,
                    read.head().sequence,
                    representation
                )?,
                expected as u64
            );
        }
        Ok(())
    }

    #[test]
    fn comparison_expires_after_current_publication() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(
            root.path().join("memo.txt"),
            "original content\n".repeat(80),
        )?;
        let kernel = crate::Kernel::open(root.path(), None)?;
        kernel.index()?;
        let old = kernel.read_file("memo.txt", 1, 1, 100)?;
        let value = serde_json::to_value(&old)?;
        assert!(
            kernel
                .usage_baseline(
                    &value,
                    Some(old.generation),
                    ResponseRepresentation::LogicalResultJson
                )
                .is_ok()
        );
        std::fs::write(root.path().join("memo.txt"), "changed content\n")?;
        kernel.index()?;
        assert!(matches!(
            kernel.usage_baseline(
                &value,
                Some(old.generation),
                ResponseRepresentation::LogicalResultJson
            ),
            Err(BaselineUnavailable::RevisionMismatch)
        ));
        let span = strict_span(&kernel, UsageOperation::ReadFile, ClientFamily::Codex)?;
        kernel.finish_usage(
            span,
            Some(&value),
            400,
            false,
            ResponseRepresentation::LogicalResultJson,
        );
        assert_eq!(
            kernel.usage_report(30)?.report.baseline_unavailable
                [&BaselineUnavailable::RevisionMismatch],
            1
        );
        Ok(())
    }

    #[test]
    fn compact_measurements_compare_large_sources_without_loading_payloads() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(
            root.path().join("large.txt"),
            "Original large context fixture line.\n".repeat(40_000),
        )?;
        let kernel = crate::Kernel::open(root.path(), None)?;
        kernel.index()?;
        let response = kernel.read_file("large.txt", 1, 1, 100)?;
        let value = serde_json::to_value(&response)?;
        let (baseline, _) = kernel
            .usage_baseline(
                &value,
                Some(response.generation),
                ResponseRepresentation::LogicalResultJson,
            )
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        assert!(
            baseline.utf8_bytes > 1_048_576,
            "The former full-text cap must not reject compact counters"
        );
        assert_eq!(baseline.unique_sources, 1);
        Ok(())
    }

    #[test]
    fn shared_calibration_uses_helper_even_with_local_inference_compiled() -> Result<()> {
        // The private helper takes an already selected canonical path. macOS
        // commonly exposes its default temporary directory through /var.
        let directory = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let bytes = serde_json::to_vec(
            &serde_json::json!({"version":"1.0","truncation":null,"padding":null,
            "added_tokens":[],"normalizer":null,"pre_tokenizer":{"type":"Whitespace"},
            "post_processor":null,"decoder":null,"model":{"type":"WordLevel","vocab":{"[UNK]":0,"copper":1},"unk_token":"[UNK]"}}),
        )?;
        std::fs::write(directory.path().join("tokenizer.json"), &bytes)?;
        let path = directory.path().join("definition.json");
        use sha2::{Digest, Sha256};
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"schema":2,
            "tokenizer_file":"tokenizer.json","tokenizer_sha256":format!("{:x}",Sha256::digest(&bytes)),
            "model_revision_sha256":"a".repeat(64),"add_special_tokens":false,"framing":{"prefix":"","suffix":""}}))?,
        )?;
        #[cfg(feature = "local-inference")]
        assert_eq!(
            CalibrationTokenizer::open(false, &path)?.count("copper copper")?,
            2
        );
        let result = CalibrationTokenizer::open(true, &path);
        let error = match result {
            Ok(_) => anyhow::bail!("service bypassed absent helper"),
            Err(error) => error,
        };
        assert!(
            format!("{error:#}").contains("native adapter not installed"),
            "{error:#}"
        );
        Ok(())
    }

    #[test]
    fn compact_measurements_compare_small_reads_from_large_catalog() -> Result<()> {
        let root = tempfile::tempdir()?;
        for file in 0..32 {
            let source: String = (0..256).map(|item| format!("/// Original measurement fixture.\npub fn fixture_{file}_{item}(value: usize) -> usize {{ value + {item} }}\n")).collect();
            std::fs::write(root.path().join(format!("fixture_{file}.rs")), source)?;
        }
        let kernel = crate::Kernel::open(root.path(), None)?;
        // Rich metadata keeps this regression fixture above the historical 8 MiB limit.
        kernel.configure_index_detail(airk_core::extraction::IndexDetail::Balanced)?;
        kernel.index()?;
        // The plain index (3f3baa75a) keeps each file's inventory metadata in
        // `files.metadata` instead of one `current-metadata` file per source.
        let metadata_bytes: u64 = rusqlite::Connection::open_with_flags(
            kernel.store.directory().join("index.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?
        .query_row("SELECT total(length(metadata)) FROM files", [], |row| {
            row.get::<_, f64>(0)
        })? as u64;
        assert!(
            metadata_bytes > 8_388_608,
            "fixture must exceed the former inventory comparison limit"
        );
        let response = kernel.read_file("fixture_0.rs", 1, 2, 250)?;
        let value = serde_json::to_value(&response)?;
        let (baseline, _) = kernel
            .usage_baseline(
                &value,
                Some(response.generation),
                ResponseRepresentation::LogicalResultJson,
            )
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        assert_eq!(baseline.unique_sources, 1);
        assert!(baseline.utf8_bytes > serde_json::to_vec(&value)?.len() as u64);
        Ok(())
    }

    #[test]
    fn index_observations_record_exact_work_and_failures() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(
            root.path().join("fixture.txt"),
            "original accounting fixture",
        )?;
        let kernel = crate::Kernel::open(root.path(), None)?;
        kernel.initialize()?;
        for attempt in 0..3 {
            let writer = (attempt == 2).then(|| kernel.store.lock()).transpose()?;
            let span = strict_span(
                &kernel,
                UsageOperation::Index,
                ClientFamily::NativeScheduler,
            )?;
            let result = kernel.index();
            if attempt == 2 {
                let error = result.as_ref().unwrap_err();
                assert_eq!(
                    error
                        .downcast_ref::<crate::diagnostics::IndexFailureStage>()
                        .map(|stage| stage.0),
                    Some("writer_admission")
                );
                assert!(
                    matches!(
                        error.downcast_ref::<std::fs::TryLockError>(),
                        Some(std::fs::TryLockError::WouldBlock)
                    ),
                    "writer admission must retain the native lock cause"
                );
            } else {
                let report = result.as_ref().unwrap();
                assert_eq!(
                    (report.indexed, report.reused),
                    if attempt == 0 { (1, 0) } else { (0, 1) }
                );
                assert_eq!(report.source_bytes, 27);
            }
            let logical = result.as_ref().ok().map(serde_json::to_value).transpose()?;
            let bytes = logical
                .as_ref()
                .map(serde_json::to_vec)
                .transpose()?
                .map_or(0, |value| value.len());
            kernel.finish_usage(
                span,
                logical.as_ref(),
                bytes,
                result.is_err(),
                ResponseRepresentation::LogicalResultJson,
            );
            drop(writer);
            assert_eq!(kernel.usage_report(30)?.report.calls, attempt + 1);
        }
        let report = kernel.usage_report(30)?;
        assert_eq!(report.report.clients[&ClientFamily::NativeScheduler], 3);
        let work = &report.report.operations[&UsageOperation::Index];
        assert_eq!((work.successful, work.failed, work.empty), (2, 1, 0));
        assert_eq!((work.index_work.indexed, work.index_work.reused), (1, 1));
        assert_eq!(work.index_work.processed_source_bytes, 54);
        assert!(report.report.comparisons.is_empty());
        Ok(())
    }

    #[test]
    fn adapter_observation_preserves_revision_baseline_feedback_and_privacy() -> anyhow::Result<()>
    {
        let root = tempfile::tempdir()?;
        std::fs::write(
            root.path().join("memo.md"),
            "# Private fixture\nconfidential_zircon_word\nA larger piece of original fixture evidence.\n",
        )?;
        let kernel = crate::Kernel::open(root.path(), None)?;
        kernel.index()?;
        let span = strict_span(&kernel, UsageOperation::Search, ClientFamily::Codex)?;
        let request_id = span.request_id().unwrap();
        let result = kernel.search(&airk_core::SearchQuery {
            text: "confidential_zircon_word".into(),
            path_prefix: None,
            limit: 1,
            max_bytes: 80,
        })?;
        let value = serde_json::to_value(&result)?;
        kernel.finish_usage(
            span,
            Some(&value),
            serde_json::to_vec(&value)?.len(),
            false,
            ResponseRepresentation::LogicalResultJson,
        );
        let report = kernel.usage_report(30)?;
        assert_eq!(report.report.calls, 1);
        assert_eq!(
            report.report.comparisons[&BaselineKind::FullReturnedSources].compared_calls,
            1
        );
        assert_eq!(
            kernel.usage_report(30)?.report.calls,
            1,
            "reports must not count themselves"
        );
        let ledger = std::fs::read(
            root.path()
                .join(".airk/collections-1.2/default/usage.sqlite3"),
        )?;
        assert!(!String::from_utf8_lossy(&ledger).contains("confidential_zircon_word"));
        assert!(!String::from_utf8_lossy(&ledger).contains("memo.md"));
        kernel.usage_feedback(&request_id, Usefulness::Useful)?;
        assert_eq!(kernel.usage_report(30)?.health.useful_feedback, 1);
        kernel.usage_feedback(&request_id, Usefulness::NotUseful)?;
        let updated = kernel.usage_report(30)?;
        assert_eq!(updated.health.useful_feedback, 0);
        assert_eq!(updated.health.not_useful_feedback, 1);
        assert!(
            kernel
                .usage_feedback("00000000000000000000000000000000", Usefulness::Useful)
                .is_err()
        );
        Ok(())
    }
}

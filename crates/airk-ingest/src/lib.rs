// SPDX-License-Identifier: Apache-2.0
//! Native code/document extraction and UTF-8 fallback, with explicit exclusions.
use airk_core::{
    Artifact, Chunk, DocumentLocation, EXTRACTOR_VERSION, Snapshot, generated_files::JudgedFiles,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::fs::File;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

mod actions;
pub mod adapters;
mod build_cmake;
mod build_facts;
mod build_make;
pub mod chunking;
mod compose;
mod composite;
pub mod continuity;
mod detail;
mod extraction_jobs;
mod extraction_pool;
pub mod file_checks;
mod file_kind;
pub use file_kind::of as kind_of_file;
pub mod folder_size;
pub mod generated_files;
pub mod retention;
pub use extraction_pool::ExtractionExecution;
pub use source_read::SourceFileInUse;
#[cfg(any(test, feature = "test-support"))]
pub use source_read::{InUseFaultGuard, inject_in_use};
mod control_capture;
pub mod control_snapshot;
pub mod header_context;
mod host_components;
mod host_html;
mod host_prose;
mod instruction_documents;
mod languages_a;
mod languages_b_data;
mod languages_b_functional;
mod languages_b_r_perl_groovy;
mod msbuild;
pub mod native_name_boundary;
mod notebook;
pub mod observations;
pub mod permanent_policy;
mod policy_ignore;
pub use policy_ignore::GitReferenceFailure;
pub mod priority;
mod project_build;
mod project_schemas;
pub use project_schemas::{
    DependencyScope, MAX_PROJECT_SIGNALS, ProjectSignal, ProjectSignals, SignalKind, conjunction,
    is_solution, project_signals, reads_project_signals,
};
mod razor;
pub mod read_counts;
pub mod remembered_folders;
mod repository_binding;
pub mod repository_discovery;
mod repository_syntax;
pub mod root_identity;
mod scss;
mod semantic_projection;
mod source_read;
pub use source_read::{
    capture_input, may_stay, read_git_marker, read_live_source, read_protected_path,
    verify_admitted_source, verify_saved_source,
};
mod shader_and_kernel_sources;
pub mod source_scope;
mod source_text;
mod specialist_business;
mod specialist_hardware;
mod specialist_vendor;
mod structured_view;
mod structured_yaml;
mod syntax_repairs;

pub const MAX_FILE_BYTES: usize = airk_core::extraction::MAX_SOURCE_BYTES;
/// Structured parsers never inherit the larger raw-file admission ceiling.
pub(crate) const MAX_STRUCTURED_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_CORPUS_BYTES: usize = 4 * 1024 * 1024 * 1024;
pub const MAX_EXTRACTED_CORPUS_BYTES: usize = 8 * 1024 * 1024 * 1024;
pub const MAX_FILES: usize = 100_000;
pub const MAX_DISCOVERY_ENTRIES: usize = 1_000_000;
pub const MAX_SCAN_READ_BYTES: usize = 16 * 1024 * 1024 * 1024;

type DiscoveryObserver = Box<dyn FnMut(u64)>;
thread_local! {
    static DISCOVERY_OBSERVER: std::cell::RefCell<Option<DiscoveryObserver>> =
        const { std::cell::RefCell::new(None) };
}

/// Observe batches of discovered files during a directory walk on this thread.
pub fn with_discovery_progress<T>(
    observer: impl FnMut(u64) + 'static,
    work: impl FnOnce() -> T,
) -> T {
    struct Reset(Option<DiscoveryObserver>);
    impl Drop for Reset {
        fn drop(&mut self) {
            let previous = self.0.take();
            let _ = DISCOVERY_OBSERVER.try_with(|slot| *slot.borrow_mut() = previous);
        }
    }
    let previous = DISCOVERY_OBSERVER.with(|slot| slot.borrow_mut().replace(Box::new(observer)));
    let _reset = Reset(previous);
    work()
}

fn notify_discovered(count: u64) {
    if count == 0 {
        return;
    }
    let _ = DISCOVERY_OBSERVER.try_with(|slot| {
        if let Some(observer) = slot.borrow_mut().as_mut() {
            observer(count);
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanLimits {
    pub file_bytes: usize,
    pub corpus_bytes: usize,
    pub extracted_bytes: usize,
    pub files: usize,
    pub discovery_entries: usize,
    pub read_bytes: usize,
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            file_bytes: MAX_FILE_BYTES,
            corpus_bytes: MAX_CORPUS_BYTES,
            extracted_bytes: MAX_EXTRACTED_CORPUS_BYTES,
            files: MAX_FILES,
            discovery_entries: MAX_DISCOVERY_ENTRIES,
            read_bytes: MAX_SCAN_READ_BYTES,
        }
    }
}

impl ScanLimits {
    pub fn maximum() -> Self {
        Self {
            file_bytes: MAX_FILE_BYTES,
            corpus_bytes: 64 * 1024 * 1024 * 1024,
            extracted_bytes: 128 * 1024 * 1024 * 1024,
            files: 1_000_000,
            discovery_entries: 10_000_000,
            read_bytes: 128 * 1024 * 1024 * 1024,
        }
    }

    pub fn validate(self) -> Result<()> {
        let maximum = Self::maximum();
        ensure!(
            (1..=maximum.file_bytes).contains(&self.file_bytes),
            "file limit must be 1..256 MiB"
        );
        ensure!(
            (1..=maximum.corpus_bytes).contains(&self.corpus_bytes),
            "corpus limit must be 1 byte..64 GiB"
        );
        ensure!(
            (1..=maximum.extracted_bytes).contains(&self.extracted_bytes),
            "extracted limit must be 1 byte..128 GiB"
        );
        ensure!(
            (1..=maximum.files).contains(&self.files),
            "file count limit must be 1..1000000"
        );
        ensure!(
            (1..=maximum.discovery_entries).contains(&self.discovery_entries),
            "discovery limit must be 1..10000000"
        );
        ensure!(
            (1..=maximum.read_bytes).contains(&self.read_bytes),
            "read limit must be 1 byte..128 GiB"
        );
        Ok(())
    }
}
mod documents;
pub use documents::docx_main_text_matches;
pub mod inventory;
mod prose;
mod provider_process;
pub mod providers;
pub mod semantic;
mod spreadsheets;
pub mod syntax;
mod tables;

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct CurrentIndexWork {
    pub changed_artifacts: usize,
    pub lexical_documents: u64,
    pub graph_records: u64,
    pub graph_read_bytes: u64,
    /// Verified base-record fetches; repeated visits may be served by an
    /// update-local authenticated proof cache.
    pub graph_base_record_reads: u64,
    pub graph_proof_cache_hits: u64,
    pub graph_proof_cache_evictions: u64,
    pub linked_lexical_bytes: u64,
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub enum IndexReportSchema {
    #[default]
    #[serde(rename = "airk.index.report/2")]
    V2,
}

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct IndexReport {
    #[serde(default)]
    pub schema: IndexReportSchema,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<airk_core::execution::ExecutionPlan>,
    /// Elapsed from index admission until committed lexical/fact evidence is readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_ready_us: Option<u64>,
    /// Changed-path work from the current runtime; logical counts, not physical I/O.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<CurrentIndexWork>,
    /// Content-free cleanup outcome code after a successful publication.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance_error: Option<String>,
    /// Selection warnings do not imply that an eligible file was skipped.
    #[serde(default)]
    pub selection_diagnostics: Vec<SkippedFile>,
    #[serde(default)]
    pub selection_diagnostics_truncated: usize,

    /// Extraction workers requested before admission.
    #[serde(default)]
    pub extraction_workers_requested: usize,
    #[serde(default)]
    pub extraction_worker_limit: usize,
    #[serde(default)]
    pub extraction_workers_spawned: usize,
    #[serde(default)]
    pub extraction_parallel_jobs: u64,
    #[serde(default)]
    pub extraction_serial_jobs: u64,
    /// Summed extraction job wall time, including overlapping jobs; not CPU time.
    #[serde(default)]
    pub extraction_work_us: u64,
    #[serde(default)]
    pub extraction_wait_us: u64,
    /// Source bytes retained by admitted unfinished/completed jobs.
    #[serde(default)]
    pub extraction_source_peak_bytes: u64,
    /// One captured source held outside job admission while the batch drains.
    #[serde(default)]
    pub extraction_coordinator_source_peak_bytes: u64,
    /// Declared completed serialized payload capacity; not an object/RSS bound.
    #[serde(default)]
    pub extraction_result_bound_bytes: u64,
    #[serde(default)]
    pub scan_extract_us: u64,
    #[serde(default)]
    pub publish_us: u64,
    pub generation: u64,
    pub collection: String,
    pub indexed: usize,
    pub reused: usize,
    /// Only explicitly requested paths were observed; other bindings were retained.
    #[serde(default)]
    pub path_scoped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discovery_readiness: Option<airk_core::readiness::DiscoveryReadiness>,
    /// Retained inputs recreated after a missing-object reuse miss in this scan.
    #[serde(default, skip_serializing_if = "count_is_zero")]
    pub repaired_retained_artifacts: usize,
    /// Bounded fresh scans after retained-object loss before journal admission.
    #[serde(default, skip_serializing_if = "count_is_zero")]
    pub retained_repair_retries: usize,
    pub removed: usize,
    pub source_bytes: usize,
    pub skipped_truncated: usize,
    pub skipped: Vec<SkippedFile>,
}

fn count_is_zero(value: &usize) -> bool {
    *value == 0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
    /// Stable cause for an extraction skip or lexical fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

pub fn scan(root: &Path, data_dir: &Path, previous: &Snapshot) -> Result<(Snapshot, IndexReport)> {
    scan_with_limits(
        root,
        data_dir,
        previous,
        MAX_DISCOVERY_ENTRIES,
        MAX_SCAN_READ_BYTES,
    )
}

fn scan_with_limits(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    max_entries: usize,
    max_read_bytes: usize,
) -> Result<(Snapshot, IndexReport)> {
    scan_streaming_with_limits(
        root,
        data_dir,
        previous,
        &previous.roots,
        max_entries,
        max_read_bytes,
        |artifact, _| Ok(artifact.clone()),
    )
}

/// Emit one bounded artifact and its original source bytes at a time. The callback
/// may retain payloads and return compact inventory metadata instead of source text.
pub fn scan_streaming(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    emit: impl FnMut(&Artifact, &[u8]) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport)> {
    scan_streaming_with_limits(
        root,
        data_dir,
        previous,
        roots,
        MAX_DISCOVERY_ENTRIES,
        MAX_SCAN_READ_BYTES,
        emit,
    )
}

fn scan_streaming_with_limits(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    max_entries: usize,
    max_read_bytes: usize,
    emit: impl FnMut(&Artifact, &[u8]) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport)> {
    scan_streaming_configured(
        root,
        data_dir,
        previous,
        roots,
        ScanLimits {
            discovery_entries: max_entries,
            read_bytes: max_read_bytes,
            ..ScanLimits::default()
        },
        emit,
    )
}

pub fn scan_streaming_with_budgets(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    emit: impl FnMut(&Artifact, &[u8]) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport)> {
    limits.validate()?;
    scan_streaming_configured(root, data_dir, previous, roots, limits, emit)
}

fn scan_streaming_configured(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    mut emit: impl FnMut(&Artifact, &[u8]) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport)> {
    let policy = adapters::profile::ExtractionPolicy {
        retained_profile: None,
        legacy_fallback_detail: None,
        detail: None,
        version: 1,
        rules: vec![],
    };
    scan_streaming_profiled(
        root,
        data_dir,
        previous,
        roots,
        limits,
        &policy,
        false,
        |path, hash, _profile| {
            Ok(previous
                .artifacts
                .get(path)
                .filter(|old| {
                    old.content_hash == hash.to_string()
                        && previous.extractor_version == EXTRACTOR_VERSION
                })
                .cloned())
        },
        |_, artifact, bytes| emit(artifact, bytes),
    )
}

/// V2 profile-aware scan. Lookup is collection-scoped and returns verified,
/// correctly rebound artifacts; selection precedes lookup and full rebuilds
/// bypass it. Failed lookups abort rather than silently omitting evidence.
#[allow(clippy::too_many_arguments)]
pub fn scan_streaming_v2_with_budgets(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    lookup: impl FnMut(
        &str,
        &airk_core::identity::Sha256Digest,
        &airk_core::extraction::ExtractionProfile,
    ) -> Result<Option<Artifact>>,
    emit: impl FnMut(&airk_core::extraction::ExtractionProfile, &Artifact, &[u8]) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport)> {
    limits.validate()?;
    scan_streaming_profiled(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        lookup,
        emit,
    )
}

#[allow(clippy::too_many_arguments)]
fn scan_streaming_profiled(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    mut lookup: impl FnMut(
        &str,
        &airk_core::identity::Sha256Digest,
        &airk_core::extraction::ExtractionProfile,
    ) -> Result<Option<Artifact>>,
    mut emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport)> {
    let (snapshot, report, _) = scan_observed_profiled(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        ExtractionExecution::default(),
        None,
        None.into(),
        |request| {
            Ok(
                lookup(request.path, request.source_hash, request.profile)?.map(|artifact| {
                    observations::VerifiedReuse {
                        artifact,
                        basis: observations::ReuseBasis::SamePath,
                    }
                }),
            )
        },
        |profile, artifact, bytes, _| emit(profile, artifact, bytes),
    )?;
    Ok((snapshot, report))
}

/// Complete, budgeted observations plus independently verified extraction reuse.
/// The caller owns collection isolation, payload verification and binding. Reuse
/// basis does not establish continuity. No observation escapes a failed scan.
#[allow(clippy::too_many_arguments)]
pub fn scan_observed_v2_with_budgets(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    lookup: impl FnMut(observations::ReuseRequest<'_>) -> Result<Option<observations::VerifiedReuse>>,
    mut emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport, observations::ScanObservation)> {
    limits.validate()?;
    scan_observed_profiled(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        ExtractionExecution::default(),
        None,
        None.into(),
        lookup,
        |profile, artifact, bytes, _| emit(profile, artifact, bytes),
    )
}

/// Preserve mapped path-free payloads through persistence without flattening them
/// into the legacy artifact representation and reparsing source.
#[allow(clippy::too_many_arguments)]
pub fn scan_payloads_with_budgets(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    lookup: impl FnMut(observations::ReuseRequest<'_>) -> Result<Option<observations::VerifiedReuse>>,
    emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
        Option<&airk_core::extraction::ExtractionPayload>,
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport, observations::ScanObservation)> {
    limits.validate()?;
    scan_observed_profiled(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        ExtractionExecution::default(),
        None,
        None.into(),
        lookup,
        emit,
    )
}

/// Parallelize only bounded pure cache misses; reads, reuse and retention stay ordered.
#[allow(clippy::too_many_arguments)]
pub fn scan_payloads_with_execution(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    execution: ExtractionExecution,
    lookup: impl FnMut(observations::ReuseRequest<'_>) -> Result<Option<observations::VerifiedReuse>>,
    emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
        Option<&airk_core::extraction::ExtractionPayload>,
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport, observations::ScanObservation)> {
    scan_payloads_with_execution_paths(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        execution,
        None,
        lookup,
        emit,
    )
}

/// Refresh explicit logical paths while preserving all other committed bindings.
/// Hints restrict discovery; normal ignore rules and protected source reads apply.
#[allow(clippy::too_many_arguments)]
pub fn scan_payloads_with_execution_paths(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    execution: ExtractionExecution,
    paths: Option<&std::collections::BTreeSet<String>>,
    lookup: impl FnMut(observations::ReuseRequest<'_>) -> Result<Option<observations::VerifiedReuse>>,
    emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
        Option<&airk_core::extraction::ExtractionPayload>,
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport, observations::ScanObservation)> {
    scan_payloads_with_execution_source_policy(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        execution,
        paths,
        None,
        lookup,
        emit,
    )
}

/// Canonical scanner with a separately admitted permanent native source policy.
/// Filtering occurs before directory traversal, header capture or source hashing.
#[allow(clippy::too_many_arguments)]
pub fn scan_payloads_with_execution_source_policy<'a>(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    execution: ExtractionExecution,
    paths: Option<&std::collections::BTreeSet<String>>,
    source_rules: impl Into<generated_files::SourceRules<'a>>,
    lookup: impl FnMut(observations::ReuseRequest<'_>) -> Result<Option<observations::VerifiedReuse>>,
    emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
        Option<&airk_core::extraction::ExtractionPayload>,
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport, observations::ScanObservation)> {
    limits.validate()?;
    execution.validate()?;
    scan_observed_profiled(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        execution,
        paths,
        source_rules.into(),
        lookup,
        emit,
    )
}

/// Native reviewed refresh only. All actual ignore inputs use protected capture;
/// absent/unsupported policy/configuration refuses qualification before scanning.
#[allow(clippy::too_many_arguments)]
pub fn scan_payloads_with_optional_control_snapshot<'a>(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    execution: ExtractionExecution,
    paths: Option<&std::collections::BTreeSet<String>>,
    source_rules: impl Into<generated_files::SourceRules<'a>>,
    controls: Option<std::sync::Arc<control_snapshot::ControlSnapshot>>,
    checks: Option<file_checks::FileChecks<'_>>,
    lookup: impl FnMut(observations::ReuseRequest<'_>) -> Result<Option<observations::VerifiedReuse>>,
    emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
        Option<&airk_core::extraction::ExtractionPayload>,
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport, observations::ScanObservation)> {
    ensure!(
        controls.is_none() || policy.declared_configurations().is_empty(),
        "tracked refresh requires reviewed full fallback for declared extraction dependencies"
    );
    limits.validate()?;
    execution.validate()?;
    scan_observed_profiled_controlled(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        execution,
        paths,
        source_rules.into(),
        controls,
        checks,
        lookup,
        emit,
    )
}

#[allow(clippy::too_many_arguments)]
fn scan_observed_profiled(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    execution: ExtractionExecution,
    paths: Option<&std::collections::BTreeSet<String>>,
    rules: generated_files::SourceRules<'_>,
    lookup: impl FnMut(observations::ReuseRequest<'_>) -> Result<Option<observations::VerifiedReuse>>,
    emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
        Option<&airk_core::extraction::ExtractionPayload>,
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport, observations::ScanObservation)> {
    scan_observed_profiled_controlled(
        root,
        data_dir,
        previous,
        roots,
        limits,
        policy,
        full_reindex,
        execution,
        paths,
        rules,
        None,
        None,
        lookup,
        emit,
    )
}

/// The scan. With `checks`, it reads the values of every file it opens, and
/// with stored values it leaves a file unopened whose values are unchanged
/// (`file_checks`). Emitting an unopened file passes no source bytes.
#[allow(clippy::too_many_arguments)]
fn scan_observed_profiled_controlled(
    root: &Path,
    data_dir: &Path,
    previous: &Snapshot,
    roots: &BTreeMap<String, String>,
    limits: ScanLimits,
    policy: &adapters::profile::ExtractionPolicy,
    full_reindex: bool,
    execution: ExtractionExecution,
    paths: Option<&std::collections::BTreeSet<String>>,
    rules: generated_files::SourceRules<'_>,
    controls: Option<std::sync::Arc<control_snapshot::ControlSnapshot>>,
    checks: Option<file_checks::FileChecks<'_>>,
    mut lookup: impl FnMut(
        observations::ReuseRequest<'_>,
    ) -> Result<Option<observations::VerifiedReuse>>,
    emit: impl FnMut(
        &airk_core::extraction::ExtractionProfile,
        &Artifact,
        &[u8],
        Option<&airk_core::extraction::ExtractionPayload>,
    ) -> Result<Artifact>,
) -> Result<(Snapshot, IndexReport, observations::ScanObservation)> {
    let _counting = read_counts::start();
    let source_policy = rules.policy;
    let remembered = rules.remembered();
    if let Some(source_policy) = source_policy {
        source_policy.validate()?;
    }
    let setting = rules.setting();
    ensure!(
        paths.is_none() || !setting.is_on(),
        "generated files are judged only over all files of the folder"
    );
    use observations::DisappearanceCause;
    let mut observation = observations::ScanObservation::default();
    let registry = adapters::registry::AdapterRegistry::baseline();
    policy.validate(&registry)?;
    let root = root.canonicalize().context("resolve workspace root")?;
    source_scope::require_source_root(&root)?;
    ensure!(
        root.to_string_lossy() == previous.root,
        "workspace root identity changed; collection binding must be preserved"
    );
    let data_dir = data_dir.canonicalize().context("resolve index directory")?;
    let mut report = IndexReport {
        collection: previous.collection.clone(),
        ..Default::default()
    };
    let mut sink = extraction_jobs::ScanSink::new(previous, limits, emit);
    let mut pool = extraction_pool::OrderedPool::new(execution, extraction_jobs::extract)?;
    report.extraction_workers_requested = execution.workers;
    report.extraction_worker_limit = execution.workers;
    report.extraction_result_bound_bytes =
        (execution.workers * airk_core::extraction::MAX_PAYLOAD_BYTES) as u64;
    let mut read_bytes = 0usize;
    let mut sources = vec![(String::new(), root.clone())];
    for (alias, value) in roots {
        let source = Path::new(value).canonicalize()?;
        ensure!(
            source.to_str() == Some(value.as_str()),
            "additional source root identity changed"
        );
        sources.push((format!("@{alias}/"), source));
    }
    for (prefix, source) in &sources {
        source_scope::require_source_root(source)?;
        observations::verify_root(source, &mut observation.usage, limits.discovery_entries)?;
        observation.roots.insert(
            prefix.trim_start_matches('@').trim_end_matches('/').into(),
            source.to_str().context("non-UTF-8 source root")?.into(),
        );
    }
    let (captured_context, captured_sources) = capture_header_inputs(
        &sources,
        &data_dir,
        policy,
        limits,
        &mut observation.usage,
        &mut read_bytes,
        source_policy,
        &remembered,
    )?;
    // Stored values count only under the same inputs. The check starts here,
    // with its clocks, before any walk.
    let (mut values, mut stored, held_refusals, started, mut stamping) = match checks {
        Some(checks) => {
            let inputs = file_checks::inputs_digest(policy, &registry, &captured_sources)?;
            observation.checked.inputs = Some(inputs);
            observation.checked.limits = checks.limits;
            let started = match checks.start {
                Some(start) => file_checks::Started::at(start),
                None => file_checks::Started::now(checks.values),
            };
            (
                Some(checks.values),
                checks.stored.filter(|stored| stored.inputs == inputs),
                checks.held_refusals.filter(|held| held.inputs == inputs),
                Some(started),
                Some(checks.environment),
            )
        }
        None => (None, None, None, None, None),
    };
    let admit = || -> Result<Vec<_>> {
        let mut admitted = Vec::new();
        for (prefix, source) in &sources {
            if let Some(policy) = source_policy {
                let root = source.to_str().context("non-UTF-8 source root")?;
                // Only a definite exclusion leaves a root out. A root that cannot
                // be compared with the policy ends the scan.
                if !permanent_policy::allows_checked(policy, root, "", true)? {
                    continue;
                }
            }
            // A path-scoped scan keeps no roster, so it reads no marker file.
            let examiner = if paths.is_none() {
                repository_discovery::Examiner::shared(source)
            } else {
                repository_discovery::Examiner::branches(source)
            };
            admitted.push((prefix, source, examiner));
        }
        Ok(admitted)
    };
    let selected_in = |prefix: &str| -> Option<Vec<String>> {
        paths.map(|paths| {
            paths
                .iter()
                .filter_map(|path| path.strip_prefix(prefix))
                .map(str::to_owned)
                .collect()
        })
    };
    let mut admitted = admit()?;
    // Two kinds of scan walk every root before any document is read. Any other
    // scan reads each document as the walk finds it.
    //
    // Generated files are judged over the whole list.
    let judging = paths.is_none() && !setting.is_off();
    // A scan with file checks takes each file's stamp from the protected walker
    // that admitted it (`policy_ignore`). In a folder without permanent
    // restrictions that walker must admit what the ordinary walk admits. If it
    // withholds a branch or refuses, the walk is repeated as the ordinary one,
    // which a refresh someone asked for also takes, and every file is read with
    // no stamp kept.
    let restricted = controls.is_some() || source_policy.is_some_and(permanent_policy::restricts);
    let mut announced = 0u64;
    let mut walkers = Vec::new();
    let collected = loop {
        if !judging && (restricted || stamping.is_none()) {
            break None;
        }
        let mut entries = Vec::new();
        let mut files = 0u64;
        let mut repeat = false;
        'roots: for (index, (prefix, source, examiner)) in admitted.iter().enumerate() {
            let (walk, walker) = discovery_walk(
                source,
                &data_dir,
                selected_in(prefix.as_str()),
                source_policy.cloned(),
                &remembered,
                controls.clone(),
                Some(examiner.clone()),
                stamping.as_ref(),
            );
            walkers.push(walker);
            for entry in walk {
                if entry
                    .as_ref()
                    .is_err_and(|error| error.is::<policy_ignore::WalkRepeated>())
                {
                    repeat = true;
                    break 'roots;
                }
                ensure!(
                    observation.usage.charged_entries() + entries.len() < limits.discovery_entries,
                    "workspace discovery entry budget exhausted; previous generation retained"
                );
                let failed = entry.is_err();
                if entry
                    .as_ref()
                    .is_ok_and(|item| item.file_type().is_some_and(|kind| kind.is_file()))
                {
                    files += 1;
                    if files >= announced + 32 {
                        notify_discovered(files - announced);
                        announced = files;
                    }
                }
                entries.push((index, entry));
                // What was found before the failure is still read, so that an
                // earlier failure there is the one that is reported.
                if failed {
                    break 'roots;
                }
            }
        }
        if !repeat {
            notify_discovered(files.saturating_sub(announced));
            break Some(entries);
        }
        walkers.clear();
        observation.checked.walk_repeated = true;
        stored = None;
        stamping = None;
        admitted = admit()?;
    };
    let mut judged = Vec::new();
    let found = collected.as_deref().unwrap_or_default();
    if paths.is_none() && found.last().is_none_or(|(_, entry)| entry.is_ok()) {
        for (index, (prefix, source, _)) in admitted.iter().enumerate() {
            let found = found
                .iter()
                .filter(|(root, _)| *root == index)
                .filter_map(|(_, entry)| entry.as_ref().ok());
            judged.push(generated_files::judge(
                &setting,
                source_policy,
                source,
                prefix.len(),
                limits.file_bytes as u64,
                found,
            )?);
        }
    }
    let prewalked = collected.is_some();
    type Walked = (usize, Option<Walker>, Result<ignore::DirEntry>);
    let entries: Box<dyn Iterator<Item = Walked> + '_> = match collected {
        Some(entries) => Box::new(
            entries
                .into_iter()
                .map(|(index, entry)| (index, walkers[index].clone(), entry)),
        ),
        None => Box::new(admitted.iter().enumerate().flat_map(
            |(index, (prefix, source, examiner))| {
                let (walk, walker) = discovery_walk(
                    source,
                    &data_dir,
                    selected_in(prefix.as_str()),
                    source_policy.cloned(),
                    &remembered,
                    controls.clone(),
                    Some(examiner.clone()),
                    stamping.as_ref(),
                );
                walk.map(move |entry| (index, walker.clone(), entry))
            },
        )),
    };
    let mut seen_dirs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut pending_link_targets: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    if paths.is_none() {
        for (prefix, _, _) in &admitted {
            let alias = prefix.trim_start_matches('@').trim_end_matches('/');
            seen_dirs
                .entry(alias.to_owned())
                .or_default()
                .insert(String::new());
        }
    }
    let scanned = (|| -> Result<()> {
        // A repeated walk names only the files that nobody announced yet.
        let mut files = 0u64;
        for (index, walker, entry) in entries {
            let (prefix, source, _) = &admitted[index];
            let (prefix, source) = (*prefix, *source);
            let left_out = judged.get(index).filter(|_| setting.is_on());
            ensure!(
                observation.usage.charged_entries() < limits.discovery_entries,
                "workspace discovery entry budget exhausted; previous generation retained"
            );
            observation.usage.discovery_entries += 1;
            let entry =
                entry.context("workspace discovery failed; previous generation retained")?;
            let Some(kind) = entry.file_type() else {
                continue;
            };
            // What is recorded by its name alone stands where the walk met it, or it
            // is gone by now and left out.
            let stands = || source_read::stands(entry.path(), &remembered);
            if !kind.is_file() {
                if entry.depth() > 0 {
                    if let Some(link_kind) = repository_discovery::classify_link(&kind) {
                        if !stands()? {
                            continue;
                        }
                        match entry
                            .path()
                            .strip_prefix(source)
                            .ok()
                            .and_then(|rel| rel.to_str())
                        {
                            Some(rel) => {
                                let rel_norm = rel.replace('\\', "/");
                                let full = format!("{prefix}{rel_norm}");
                                if left_out
                                    .is_some_and(|judged| judged.leaves_out_all_beside(&rel_norm))
                                {
                                    continue;
                                }
                                if paths.is_none_or(|selected| selected.contains(&full)) {
                                    let named =
                                        observation.record_skipped_link(prefix, &full, link_kind);
                                    // Rule 1 (F7-B3-8): read only the link's own text via
                                    // `read_link` (never opening the target), and only for
                                    // links named in the list during a complete scan.
                                    if named
                                        && paths.is_none()
                                        && let Ok(raw_target) = fs::read_link(entry.path())
                                    {
                                        let alias =
                                            prefix.trim_start_matches('@').trim_end_matches('/');
                                        pending_link_targets
                                            .entry(alias.to_owned())
                                            .or_default()
                                            .push((rel_norm, raw_target));
                                    }
                                }
                            }
                            None => {
                                if paths.is_none() {
                                    observation.record_skipped_link_unnamed(prefix, link_kind);
                                }
                            }
                        }
                    } else if kind.is_dir()
                        && paths.is_none()
                        && let Some(rel) = entry
                            .path()
                            .strip_prefix(source)
                            .ok()
                            .and_then(|rel| rel.to_str())
                    {
                        let alias = prefix.trim_start_matches('@').trim_end_matches('/');
                        seen_dirs
                            .entry(alias.to_owned())
                            .or_default()
                            .insert(rel.replace('\\', "/"));
                    }
                }
                continue;
            }
            files += 1;
            if !prewalked && files >= announced + 32 {
                notify_discovered(files - announced);
                announced = files;
            }
            let rel_path = entry
                .path()
                .strip_prefix(source)?
                .to_str()
                .context("non-UTF-8 source path is unsupported")?
                .replace('\\', "/");
            let path = format!("{prefix}{rel_path}");
            if paths.is_some_and(|selected| !selected.contains(&path)) {
                continue;
            }
            if path.len() > 4096 {
                if !stands()? {
                    continue;
                }
                sink.drain(&mut pool, &mut report, &mut observation)?;
                report.skip(SkippedFile {
                    path,
                    reason: "path exceeds 4096 bytes".into(),
                    code: Some("path_limit_exceeded".into()),
                });
                continue;
            }
            if left_out.is_some_and(|judged| judged.leaves_out(&rel_path)) {
                if !stands()? {
                    continue;
                }
                if previous.artifacts.contains_key(&path) {
                    observation
                        .disappeared
                        .insert(path, DisappearanceCause::ExcludedFromDiscovery);
                }
                continue;
            }
            if documents::is_pdf_input(&path) {
                if !stands()? {
                    continue;
                }
                // The format alone keeps this file out, so it is never opened.
                sink.drain(&mut pool, &mut report, &mut observation)?;
                observation.omit(prefix, &path);
                if previous.artifacts.contains_key(&path) {
                    observation
                        .disappeared
                        .insert(path.clone(), DisappearanceCause::Unsupported);
                }
                report.skip(SkippedFile {
                    path,
                    reason: documents::UNSUPPORTED_PDF_REASON.into(),
                    code: Some("unsupported_format".into()),
                });
                continue;
            }
            // Exclusions still consume discovery budget, but known oversized files
            // need no source read. Recheck identity/size inside the bounded reader.
            let source_meta = entry.path().symlink_metadata()?;
            let source_size = source_meta.len();
            let source_modified_ns = metadata_modified_ns(&source_meta);
            if source_size > limits.file_bytes as u64 {
                if !stands()? {
                    continue;
                }
                if previous.artifacts.contains_key(&path) {
                    observation
                        .disappeared
                        .insert(path.clone(), DisappearanceCause::Oversized);
                }
                sink.drain(&mut pool, &mut report, &mut observation)?;
                report.skip(SkippedFile {
                    path,
                    reason: format!("file exceeds {} byte configured limit", limits.file_bytes),
                    code: Some("file_limit_exceeded".into()),
                });
                continue;
            }
            // The ignore controls that apply to this file, for its stamp.
            let controls = walker.filter(|_| stamping.is_some()).and_then(|walker| {
                walker
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .rules_of(entry.path().parent()?)
            });
            if let (Some(values), Some(stored)) = (values.as_deref_mut(), stored.as_ref())
                && !captured_sources.contains_key(&path)
            {
                let candidate = Candidate {
                    previous,
                    stored,
                    controls: controls.as_ref(),
                    source,
                    path: &path,
                    native: entry.path(),
                    remembered: &remembered,
                };
                match unopened(candidate, values, &mut observation.checked) {
                    Unopened::Open => {}
                    Unopened::Entry(artifact, profile) => {
                        let captured = extraction_jobs::CapturedExtraction {
                            prefix: prefix.clone(),
                            hash: artifact.content_hash.parse()?,
                            path,
                            bytes: vec![],
                            profile,
                            kept: None,
                        };
                        while !pool.can_admit(0) {
                            sink.finish_next(&mut pool, &mut report, &mut observation)?;
                        }
                        pool.push_ready(
                            extraction_jobs::FreshExtraction {
                                captured,
                                prepared: extraction_jobs::PreparedExtraction::Unopened(artifact),
                            },
                            0,
                        )?;
                        continue;
                    }
                    Unopened::Refused(refusal) => {
                        sink.drain(&mut pool, &mut report, &mut observation)?;
                        if refusal.cause == file_checks::RefusalCause::Format {
                            observation.omit(prefix, &path);
                        }
                        report.skip(SkippedFile {
                            path: path.clone(),
                            reason: refusal.reason.clone(),
                            code: Some(refusal.cause.code().into()),
                        });
                        observation.checked.unopened_files += 1;
                        observation.checked.remember(path, *refusal);
                        continue;
                    }
                }
            }
            let remaining = limits.read_bytes.saturating_sub(read_bytes);
            let min_needed = source_size.min(source_read::SCAN_PREFIX_BYTES as u64);
            ensure!(
                captured_sources.contains_key(&path) || min_needed <= remaining as u64,
                "workspace raw source read budget exhausted; previous generation retained"
            );
            let select_profile_for = |prefix_bytes: &[u8]| -> Result<(
                airk_core::extraction::ExtractionProfile,
                Vec<String>,
            )> {
                let selection = {
                    let _stage = airk_core::stage_timing::scope("scan.select");
                    policy.select_in_root_captured(
                        &registry,
                        &path,
                        path.strip_prefix(prefix.as_str()).unwrap_or(&path),
                        prefix_bytes,
                        &captured_context,
                    )?
                };
                let mut profile = selection.profile;
                match policy.legacy_detail() {
                    airk_core::extraction::IndexDetail::Detailed => {
                        profile.options.remove("index_detail");
                    }
                    detail => {
                        profile
                            .options
                            .insert("index_detail".into(), detail.as_str().into());
                    }
                }
                if let Some(target) = policy.retained_profile {
                    profile = match retention::select_profile(&path, &profile, target)? {
                        retention::Selection::Qualified { retained, .. }
                        | retention::Selection::LegacyFallback { retained, .. } => retained,
                    };
                }
                profile.identity()?;
                Ok((profile, selection.ambiguity))
            };
            // With file checks, `kept` holds the values to store for this file.
            let (outcome, kept) = if let Some(bytes) = captured_sources.get(&path) {
                let bytes = bytes.clone();
                if bytes.len() > limits.file_bytes {
                    (source_read::ScanReadOutcome::Oversized, None)
                } else {
                    let selection = select_profile_for(&bytes)?;
                    let bytes_read = bytes.len();
                    (
                        source_read::ScanReadOutcome::Complete {
                            bytes,
                            selection,
                            bytes_read,
                        },
                        values.as_ref().map(|_| None),
                    )
                }
            } else {
                let _stage = airk_core::stage_timing::scope("scan.read");
                let has_checks = values.is_some() && started.is_some();
                if has_checks {
                    observation.checked.opened_files += 1;
                }
                let read_result = source_read::read_scan_source(
                    source,
                    entry.path(),
                    &remembered,
                    limits.file_bytes,
                    remaining,
                    values.as_deref_mut(),
                    started.map(|s| s.unix_ns),
                    |prefix_bytes| {
                        let (profile, ambiguity) = select_profile_for(prefix_bytes)?;
                        let is_office =
                            matches!(profile.adapter_id.as_str(), "docx" | "xlsx" | "pptx");
                        Ok(((profile, ambiguity), is_office))
                    },
                )
                .map(|(outcome, settled)| {
                    let kept = if has_checks {
                        let stamp = settled
                            .flatten()
                            .zip(controls)
                            .map(|(values, rules)| file_checks::FileStamp { values, rules });
                        Some(stamp)
                    } else {
                        None
                    };
                    (outcome, kept)
                });
                match read_result {
                    Ok((outcome, kept)) => {
                        let bytes_read = match &outcome {
                            source_read::ScanReadOutcome::Complete { bytes_read, .. }
                            | source_read::ScanReadOutcome::OverTextLimit { bytes_read, .. }
                            | source_read::ScanReadOutcome::NotText { bytes_read, .. } => {
                                *bytes_read
                            }
                            source_read::ScanReadOutcome::Oversized => 0,
                        };
                        read_counts::read(read_counts::Kind::Document, bytes_read);
                        read_bytes += bytes_read;
                        (outcome, kept)
                    }
                    Err(error)
                        if source_read::is_source_file_in_use(&error)
                            && !is_control_or_config_path(&path, policy) =>
                    {
                        sink.drain(&mut pool, &mut report, &mut observation)?;
                        let alias = prefix.trim_start_matches('@').trim_end_matches('/');
                        let current_root = source.to_str().context("non-UTF-8 source root")?;
                        let old_root = if alias.is_empty() {
                            Some(previous.root.as_str())
                        } else {
                            previous.roots.get(alias).map(String::as_str)
                        };
                        let matching_prior = if old_root == Some(current_root) {
                            previous.artifacts.get(&path)
                        } else {
                            None
                        };
                        // F7-B2-4 / F7-RB-1 / F7-RB-2: if a held file already has a stored
                        // Format refusal from this root under the same inputs, keep that
                        // refusal and count it as left out ONLY when the file's size and
                        // modified time still match the stored values, OR its extension is
                        // in KNOWN_BINARY_EXTENSIONS (so a locked database such as `.sqlite`
                        // stays out of retries even while written). Otherwise report it as
                        // in use and drop the old refusal.
                        let stored_refusal = stored
                            .as_ref()
                            .and_then(|s| s.refused.get(&path))
                            .or_else(|| held_refusals.as_ref().and_then(|h| h.refused.get(&path)));
                        if matching_prior.is_none()
                            && old_root == Some(current_root)
                            && let Some(refusal) = stored_refusal.filter(|r| {
                                r.cause == file_checks::RefusalCause::Format
                                    && ((source_size == r.stamp.values.size
                                        && source_modified_ns == Some(r.stamp.values.modified_ns))
                                        || airk_core::omitted_files::is_known_binary_extension(
                                            &airk_core::omitted_files::extension(&path),
                                        ))
                            })
                        {
                            observation.omit(prefix, &path);
                            observation.checked.remember(path.clone(), refusal.clone());
                            report.skip(SkippedFile {
                                path,
                                reason: refusal.reason.clone(),
                                code: Some(refusal.cause.code().into()),
                            });
                            continue;
                        }
                        if let Some(prior) = matching_prior {
                            sink.retain_in_use(&path, prior)?;
                            observation.record_in_use(prefix, &path, true);
                        } else {
                            observation.record_in_use(prefix, &path, false);
                        }
                        // Clear any stored file check stamp so every later pass
                        // tries to open this file again until it is readable.
                        observation.checked.opened.insert(path.clone(), None);
                        report.skip(SkippedFile {
                            path,
                            reason: "another program is using this file".into(),
                            code: Some("file_in_use".into()),
                        });
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            };
            observation.usage.source_read_bytes = read_bytes;
            let record_ambiguity =
                |report: &mut IndexReport, path: &str, adapter_id: &str, ambiguity: &[String]| {
                    if ambiguity.is_empty() {
                        return;
                    }
                    let mut reason = format!(
                        "Ambiguous selection; selected adapter {adapter_id}: {}",
                        ambiguity
                            .iter()
                            .take(8)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("; ")
                    );
                    let mut end = reason.len().min(4096);
                    while !reason.is_char_boundary(end) {
                        end -= 1;
                    }
                    reason.truncate(end);
                    report.selection_warning(SkippedFile {
                        path: path.to_owned(),
                        reason,
                        code: None,
                    });
                };
            let (bytes, (profile, ambiguity)) = match outcome {
                source_read::ScanReadOutcome::Oversized => {
                    if previous.artifacts.contains_key(&path) {
                        observation
                            .disappeared
                            .insert(path.clone(), DisappearanceCause::Oversized);
                    }
                    sink.drain(&mut pool, &mut report, &mut observation)?;
                    report.skip(SkippedFile {
                        path,
                        reason: format!("file exceeds {} byte configured limit", limits.file_bytes),
                        code: Some("file_limit_exceeded".into()),
                    });
                    continue;
                }
                source_read::ScanReadOutcome::OverTextLimit {
                    selection: (profile, ambiguity),
                    bytes_read,
                } => {
                    report.extraction_coordinator_source_peak_bytes = report
                        .extraction_coordinator_source_peak_bytes
                        .max(bytes_read as u64);
                    record_ambiguity(&mut report, &path, &profile.adapter_id, &ambiguity);
                    sink.drain(&mut pool, &mut report, &mut observation)?;
                    if previous.artifacts.contains_key(&path) {
                        observation
                            .disappeared
                            .insert(path.clone(), DisappearanceCause::ExtractionFailed);
                    }
                    report.skip(SkippedFile {
                        path,
                        reason: file_checks::bounded_reason("text exceeds 32 MiB extraction limit"),
                        code: Some("extraction_budget_exceeded".into()),
                    });
                    continue;
                }
                source_read::ScanReadOutcome::NotText {
                    selection: (profile, ambiguity),
                    bytes_read,
                } => {
                    report.extraction_coordinator_source_peak_bytes = report
                        .extraction_coordinator_source_peak_bytes
                        .max(bytes_read as u64);
                    // A file with selection diagnostics keeps no values, so that
                    // every check opens it and reports them again (R3).
                    let kept = if ambiguity.is_empty() {
                        kept
                    } else {
                        kept.map(|_| None)
                    };
                    record_ambiguity(&mut report, &path, &profile.adapter_id, &ambiguity);
                    sink.drain(&mut pool, &mut report, &mut observation)?;
                    observation.omit(prefix, &path);
                    if previous.artifacts.contains_key(&path) {
                        observation
                            .disappeared
                            .insert(path.clone(), DisappearanceCause::Unsupported);
                    }
                    let reason = file_checks::bounded_reason(documents::NOT_TEXT_REASON);
                    if let Some(Some(stamp)) = kept {
                        observation.checked.remember(
                            path.clone(),
                            file_checks::Refusal {
                                cause: file_checks::RefusalCause::Format,
                                reason: reason.clone(),
                                stamp,
                            },
                        );
                    }
                    report.skip(SkippedFile {
                        path,
                        reason,
                        code: Some("extraction_failed".into()),
                    });
                    continue;
                }
                source_read::ScanReadOutcome::Complete {
                    bytes,
                    selection,
                    bytes_read,
                } => {
                    report.extraction_coordinator_source_peak_bytes = report
                        .extraction_coordinator_source_peak_bytes
                        .max(bytes_read as u64);
                    (bytes, selection)
                }
            };
            let content_hash = {
                let _stage = airk_core::stage_timing::scope("scan.hash");
                format!("{:x}", Sha256::digest(&bytes))
            };
            let hash = content_hash.parse::<airk_core::identity::Sha256Digest>()?;
            // A file with selection diagnostics keeps no values, so that every
            // check opens it and reports them again.
            let kept = if ambiguity.is_empty() {
                kept
            } else {
                kept.map(|_| None)
            };
            record_ambiguity(&mut report, &path, &profile.adapter_id, &ambiguity);
            let cached = if full_reindex {
                None
            } else {
                let _stage = airk_core::stage_timing::scope("scan.lookup");
                lookup(observations::ReuseRequest {
                    path: &path,
                    canonical_root: source.to_str().context("non-UTF-8 source root")?,
                    source_hash: &hash,
                    source_bytes: bytes.len(),
                    profile: &profile,
                })?
            };
            let captured = extraction_jobs::CapturedExtraction {
                prefix: prefix.clone(),
                path,
                hash,
                bytes,
                profile,
                kept,
            };
            if let Some(reused) = cached {
                let bytes = captured.bytes.len();
                if bytes <= execution.max_in_flight_source_bytes {
                    while !pool.can_admit(bytes) {
                        sink.finish_next(&mut pool, &mut report, &mut observation)?;
                    }
                    pool.push_ready(
                        extraction_jobs::FreshExtraction {
                            captured,
                            prepared: extraction_jobs::PreparedExtraction::Reused(Box::new(reused)),
                        },
                        bytes,
                    )?;
                } else {
                    sink.drain(&mut pool, &mut report, &mut observation)?;
                    sink.finish(
                        extraction_pool::Completed {
                            result: Ok(extraction_jobs::FreshExtraction {
                                captured,
                                prepared: extraction_jobs::PreparedExtraction::Reused(Box::new(
                                    reused,
                                )),
                            }),
                            work_us: 0,
                        },
                        &mut report,
                        &mut observation,
                    )?;
                }
            } else {
                observation.usage.parser_calls += 1;
                let parallel = execution.workers > 1
                    && captured.parallel_eligible()
                    && captured.bytes.len() <= execution.max_in_flight_source_bytes;
                if !parallel {
                    sink.drain(&mut pool, &mut report, &mut observation)?;
                } else {
                    while !pool.can_admit(captured.bytes.len()) {
                        sink.finish_next(&mut pool, &mut report, &mut observation)?;
                    }
                }
                if parallel {
                    let bytes = captured.bytes.len();
                    pool.push(captured, bytes)?;
                    report.extraction_parallel_jobs += 1;
                } else {
                    report.extraction_serial_jobs += 1;
                    sink.finish(
                        extraction_pool::execute(captured, extraction_jobs::extract),
                        &mut report,
                        &mut observation,
                    )?;
                }
            }
        }
        if !prewalked {
            notify_discovered(files.saturating_sub(announced));
        }
        Ok(())
    })();
    // Earlier source-order failures take precedence over a later discovery/read
    // error. Drop closes channels and joins all workers on either failure path.
    if !sink.failed {
        sink.drain(&mut pool, &mut report, &mut observation)?;
    }
    scanned?;
    if let (Some(values), Some(started)) = (values, started)
        && started.stepped_back(values)
    {
        // Files left unopened were judged by a clock now known to be wrong.
        ensure!(
            observation.checked.unopened_files == 0,
            file_checks::ClockStepped
        );
        observation.checked.distrust();
    }
    report.extraction_workers_spawned = pool.workers_spawned();
    report.extraction_source_peak_bytes = pool.source_peak_bytes as u64;
    report.extraction_wait_us = pool.wait_us;
    let mut artifacts = sink.artifacts;
    if let Some(paths) = paths {
        for (path, artifact) in &previous.artifacts {
            if !paths.contains(path) {
                artifacts.insert(path.clone(), artifact.clone());
            }
        }
    }
    let total_bytes = artifacts.values().try_fold(0usize, |sum, artifact| {
        sum.checked_add(artifact.bytes)
            .context("source corpus byte count overflow")
    })?;
    let extracted_bytes = artifacts.values().try_fold(0usize, |sum, artifact| {
        sum.checked_add(artifact.extracted_bytes())
            .context("extracted corpus byte count overflow")
    })?;
    ensure!(
        total_bytes <= limits.corpus_bytes
            && extracted_bytes <= limits.extracted_bytes
            && artifacts.len() <= limits.files,
        "merged path update exceeds configured corpus limits"
    );
    report.removed = previous
        .artifacts
        .keys()
        .filter(|path| !artifacts.contains_key(*path))
        .count();
    for path in previous.artifacts.keys() {
        if paths.is_some_and(|selected| !selected.contains(path)) {
            continue;
        }
        ensure!(
            observation.usage.charged_entries() < limits.discovery_entries,
            "previous-path reconciliation budget exhausted; previous generation retained"
        );
        observation.usage.reconciled_paths += 1;
        let (alias, relative) = if let Some(aliased) = path.strip_prefix('@') {
            let (alias, relative) = aliased
                .split_once('/')
                .context("invalid previous alias path")?;
            (alias, relative)
        } else {
            ("", path.as_str())
        };
        let old_root = if alias.is_empty() {
            Some(&previous.root)
        } else {
            previous.roots.get(alias)
        };
        let current_root = observation.roots.get(alias);
        let cause = match (old_root, current_root) {
            (_, None) => Some(DisappearanceCause::AliasRemoved),
            (Some(old), Some(current)) if old != current => Some(DisappearanceCause::AliasRebound),
            (None, _) => Some(DisappearanceCause::Unknown),
            (_, Some(current))
                if !artifacts.contains_key(path) && !observation.disappeared.contains_key(path) =>
            {
                Some(observations::reconcile_missing(
                    Path::new(current),
                    relative,
                    &mut observation.usage,
                    limits.discovery_entries,
                )?)
            }
            _ => None,
        };
        if let Some(cause) = cause {
            observation.disappeared.insert(path.clone(), cause);
        }
    }
    for (_, source) in &sources {
        observations::verify_root(source, &mut observation.usage, limits.discovery_entries)?;
    }
    observation.complete = paths.is_none();
    // Only a complete walk describes a root. A narrower one leaves no
    // examination, and the caller keeps the previous one.
    let mut omitted = std::mem::take(&mut observation.examined);
    let aliased_prefixes: Vec<&str> = admitted
        .iter()
        .filter(|(prefix, _, _)| !prefix.is_empty())
        .map(|(prefix, _, _)| prefix.as_str())
        .collect();
    let setting = setting.digest()?;
    let mut judged = judged.into_iter();
    let mut everywhere = observation.complete;
    for (prefix, source, examiner) in &admitted {
        let judged = judged.next();
        let mut examiner = repository_discovery::lock(examiner);
        let (withheld, unnamed) = examiner.take_withheld();
        everywhere &= withheld.is_empty() && unnamed == 0;
        for branch in withheld {
            report.skip(SkippedFile {
                path: format!("{prefix}{branch}"),
                reason: "the folder's own ignore rules could not be established, so nothing \
                         below it was indexed"
                    .into(),
                code: Some("ignore_rules_unavailable".into()),
            });
        }
        report.skipped_truncated += unnamed;
        if observation.complete {
            let alias = prefix.trim_start_matches('@').trim_end_matches('/');
            let mut examination = omitted.remove(alias).unwrap_or_default();
            if let Some(pending) = pending_link_targets.remove(alias)
                && !pending.is_empty()
            {
                let root_dirs = seen_dirs.remove(alias).unwrap_or_default();
                let root_indexed: BTreeSet<String> = if prefix.is_empty() {
                    artifacts
                        .keys()
                        .filter(|key| !aliased_prefixes.iter().any(|other| key.starts_with(other)))
                        .cloned()
                        .collect()
                } else {
                    artifacts
                        .keys()
                        .filter_map(|key| key.strip_prefix(prefix.as_str()).map(str::to_owned))
                        .collect()
                };
                for (link_rel, raw_target) in pending {
                    if let Some(target_rel) = repository_discovery::resolve_indexed_link_target(
                        source,
                        &link_rel,
                        &raw_target,
                        &root_dirs,
                        &root_indexed,
                    ) {
                        examination
                            .skipped_links
                            .set_indexed_target(&link_rel, target_rel);
                    }
                }
            }
            examination.boundaries = examiner.take_boundaries();
            examination.generated_files =
                judged.and_then(|judged| JudgedFiles::of(setting, judged.into_folders()));
            observation.examined.insert(alias.into(), examination);
        }
    }
    if everywhere {
        remembered.ended_everywhere();
    }
    // Parsing and extraction reuse are independent from inventory changes.
    let changed = artifacts.len() != previous.artifacts.len()
        || artifacts.iter().any(|(path, artifact)| {
            previous.artifacts.get(path).is_none_or(|old| {
                old.content_hash != artifact.content_hash
                    || old.language != artifact.language
                    || old.extraction_method != artifact.extraction_method
                    || old.parse_status != artifact.parse_status
                    || old.retained.as_ref().map(|r| (&r.object, &r.profile))
                        != artifact.retained.as_ref().map(|r| (&r.object, &r.profile))
            })
        })
        || report.indexed > 0
        || previous.extractor_version != EXTRACTOR_VERSION
        || previous.roots != *roots;
    report.generation = if changed {
        previous
            .generation
            .checked_add(1)
            .context("generation overflow")?
    } else {
        previous.generation
    };
    let mut next = Snapshot::empty(previous.root.clone());
    next.collection = previous.collection.clone();
    next.roots = roots.clone();
    next.storage_format = previous.storage_format;
    next.generation = report.generation;
    next.artifacts = artifacts;
    if !changed && let Some(manifest) = &previous.analysis {
        match semantic::check_build_inputs(&root, manifest, &remembered) {
            semantic::BuildInputsCheck::Valid => {
                next.analysis = previous.analysis.clone();
                next.imported_facts = previous.imported_facts.clone();
                next.imported_relationships = previous.imported_relationships.clone();
            }
            semantic::BuildInputsCheck::InUse(held_inputs) => {
                next.analysis = previous.analysis.clone();
                next.imported_facts = previous.imported_facts.clone();
                next.imported_relationships = previous.imported_relationships.clone();
                for input in held_inputs {
                    if observation.complete {
                        observation.record_in_use("", &input, true);
                    } else {
                        observation.in_use_paths.entry(input).or_insert(true);
                    }
                }
            }
            semantic::BuildInputsCheck::Changed => {
                next.generation = next
                    .generation
                    .checked_add(1)
                    .context("generation overflow")?;
                report.generation = next.generation;
            }
        }
    }
    report.source_bytes = total_bytes;
    Ok((next, report, observation))
}

/// Ignore/control files and declared configuration files must never be skipped
/// as in-use: if they cannot be read, AIRK cannot trust ignore rules or
/// declared configuration semantics, so the scan fails.
fn is_control_or_config_path(path: &str, policy: &adapters::profile::ExtractionPolicy) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(
        name,
        ".gitignore" | ".airkignore" | ".ignore" | ".gitmodules"
    ) || policy.declared_configurations().contains(&path)
}

/// Nanoseconds since the Unix epoch from `std::fs::Metadata`, matching
/// `airk_process::file_values::FileValues::modified_ns` so held-file refusal
/// checks compare the exact same timestamp representation.
#[cfg(windows)]
fn metadata_modified_ns(metadata: &std::fs::Metadata) -> Option<i64> {
    use std::os::windows::fs::MetadataExt;
    const UNIX_EPOCH_100NS: i64 = 116_444_736_000_000_000;
    let raw = i64::try_from(metadata.last_write_time()).ok()?;
    if raw == 0 {
        return None;
    }
    raw.checked_sub(UNIX_EPOCH_100NS)?.checked_mul(100)
}

#[cfg(unix)]
fn metadata_modified_ns(metadata: &std::fs::Metadata) -> Option<i64> {
    use std::os::unix::fs::MetadataExt;
    metadata
        .mtime()
        .checked_mul(1_000_000_000)?
        .checked_add(metadata.mtime_nsec())
}

#[cfg(not(any(windows, unix)))]
fn metadata_modified_ns(metadata: &std::fs::Metadata) -> Option<i64> {
    match metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
    {
        Ok(after) => i64::try_from(after.as_nanos()).ok(),
        Err(before) => i64::try_from(before.duration().as_nanos())
            .ok()
            .and_then(|ns| ns.checked_neg()),
    }
}

/// What the stored values allow for one walked file.
enum Unopened {
    Open,
    /// The stored entry stands, with its extraction profile.
    Entry(Box<Artifact>, airk_core::extraction::ExtractionProfile),
    /// The stored refusal stands.
    Refused(Box<file_checks::Refusal>),
}

/// One walked file that stored values might leave unopened.
struct Candidate<'a> {
    previous: &'a Snapshot,
    stored: &'a file_checks::Stored<'a>,
    /// The digest of the ignore controls that apply to it now.
    controls: Option<&'a airk_core::identity::Sha256Digest>,
    source: &'a Path,
    path: &'a str,
    native: &'a Path,
    remembered: &'a remembered_folders::RememberedFolders,
}

/// A file with an index entry may stay unopened only by its entry's stamp,
/// and a file without one only by its refusal's. Its values now are read
/// through the protected traversal, only when a stamp could match.
fn unopened(
    candidate: Candidate<'_>,
    values: &mut dyn file_checks::ValueSource,
    checked: &mut file_checks::CheckedFiles,
) -> Unopened {
    let Candidate {
        previous,
        stored,
        controls,
        source,
        path,
        native,
        remembered,
    } = candidate;
    let Some(controls) = controls else {
        return Unopened::Open;
    };
    let mut now = |stamp: &file_checks::FileStamp| {
        if stamp.rules != *controls {
            return file_checks::Observation::Unreliable;
        }
        checked.probes += 1;
        source_read::probe(source, native, remembered, values)
    };
    match previous.artifacts.get(path) {
        Some(artifact) => {
            if artifact
                .retained
                .as_ref()
                .is_some_and(|retained| retained.older_extractor)
            {
                return Unopened::Open;
            }
            let Some(profile) = artifact
                .retained
                .as_ref()
                .and_then(|retained| retained.profile.clone())
            else {
                return Unopened::Open;
            };
            match stored.entries.get(path) {
                Some(stamp) if file_checks::unchanged(Some(stamp), now(stamp), Some(controls)) => {
                    Unopened::Entry(Box::new(artifact.clone()), profile)
                }
                _ => Unopened::Open,
            }
        }
        None => match stored.refused.get(path) {
            Some(refusal)
                if file_checks::unchanged(
                    Some(&refusal.stamp),
                    now(&refusal.stamp),
                    Some(controls),
                ) =>
            {
                Unopened::Refused(Box::new(refusal.clone()))
            }
            _ => Unopened::Open,
        },
    }
}

impl IndexReport {
    fn selection_warning(&mut self, file: SkippedFile) {
        if self.selection_diagnostics.len() < 1000 {
            self.selection_diagnostics.push(file);
        } else {
            self.selection_diagnostics_truncated += 1;
        }
    }

    fn skip(&mut self, file: SkippedFile) {
        // Bound diagnostic payloads even when a tree contains many unsupported files.
        if self.skipped.len() < 1000 {
            self.skipped.push(file);
        } else {
            self.skipped_truncated += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn capture_header_inputs(
    sources: &[(String, std::path::PathBuf)],
    data_dir: &Path,
    policy: &adapters::profile::ExtractionPolicy,
    limits: ScanLimits,
    usage: &mut observations::ScanUsage,
    read_bytes: &mut usize,
    source_policy: Option<&airk_core::source_policy::SourcePolicy>,
    remembered: &remembered_folders::RememberedFolders,
) -> Result<(header_context::CapturedMap, BTreeMap<String, Vec<u8>>)> {
    // A PDF is never opened, whatever declares it. The main scan reports it.
    let mut wanted: std::collections::BTreeSet<_> = policy
        .declared_configurations()
        .into_iter()
        .filter(|path| !documents::is_pdf_input(path))
        .collect();
    let mut captured = header_context::CapturedMap::new();
    let mut bytes_by_path = BTreeMap::new();
    if wanted.is_empty() {
        return Ok((captured, bytes_by_path));
    }
    if let Some(source_policy) = source_policy {
        let mut any_documents = false;
        for (_, root) in sources {
            any_documents |= permanent_policy::allows_checked(
                source_policy,
                root.to_str().context("non-UTF-8 configuration root")?,
                "",
                true,
            )?;
        }
        if !any_documents {
            return Ok((captured, bytes_by_path));
        }
    }
    // Explicitly declared configuration paths are bounded extraction inputs,
    // independent of which documents this partition indexes. Retain every deny
    // and native boundary check; only the exact paths below can reach capture.
    let dependency_policy = source_policy.map(|policy| {
        let mut dependency = policy.clone();
        if policy.positive_includes.is_some() {
            let mut exact = std::collections::BTreeSet::new();
            for root in &policy.roots {
                for path in &wanted {
                    let relative = if root.owner && !path.starts_with('@') {
                        Some(*path)
                    } else {
                        root.aliases
                            .iter()
                            .find_map(|alias| path.strip_prefix(&format!("@{alias}/")))
                    };
                    if let Some(relative) = relative {
                        exact.insert(airk_core::index_catalog::ScopeAtom {
                            source_root_id: root.id,
                            kind: airk_core::index_catalog::PathScope::Exact,
                            path: relative.into(),
                        });
                    }
                }
            }
            dependency.positive_includes = Some(exact.into_iter().collect());
        }
        dependency
    });
    for (prefix, root) in sources {
        let selected: Vec<String> = wanted
            .iter()
            .filter_map(|path| {
                if prefix.is_empty() && path.starts_with('@') {
                    None
                } else {
                    path.strip_prefix(prefix)
                }
            })
            .map(str::to_owned)
            .collect();
        if selected.is_empty() {
            continue;
        }
        if let Some(dependency) = &dependency_policy {
            let native_root = root.to_str().context("non-UTF-8 configuration root")?;
            for relative in &selected {
                ensure!(
                    permanent_policy::allows_checked(dependency, native_root, relative, false)?,
                    native_name_boundary::NativeNameBoundaryUnavailable::new(
                        "excluded_configuration_dependency"
                    )
                );
            }
        }
        for entry in discovery_selected_with_policy(
            root,
            data_dir,
            Some(selected),
            dependency_policy.clone(),
            remembered,
        ) {
            ensure!(
                usage.charged_entries() < limits.discovery_entries,
                "header configuration discovery budget exhausted; previous generation retained"
            );
            usage.discovery_entries += 1;
            let entry = entry.context("header configuration discovery failed")?;
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(root)?
                .to_str()
                .context("non-UTF-8 configuration path")?
                .replace('\\', "/");
            let logical = format!("{prefix}{relative}");
            if !wanted.remove(logical.as_str()) {
                continue;
            }
            let maximum = limits
                .file_bytes
                .min(header_context::MAX_CONFIGURATION_BYTES);
            let size = entry.path().symlink_metadata()?.len();
            if size <= maximum as u64 {
                let remaining = limits.read_bytes.saturating_sub(*read_bytes);
                ensure!(
                    size <= remaining as u64,
                    "header configuration read budget exhausted; previous generation retained"
                );
                let bytes = {
                    let _stage = airk_core::stage_timing::scope("scan.control.headers");
                    read_source_with_budget(
                        root,
                        entry.path(),
                        remaining.min(maximum + 1),
                        remembered,
                    )?
                };
                read_counts::read(read_counts::Kind::Header, bytes.len());
                *read_bytes += bytes.len();
                usage.source_read_bytes = *read_bytes;
                if let Ok(context) = header_context::capture_configuration(&logical, &bytes) {
                    captured.insert(logical.clone(), context);
                }
                bytes_by_path.insert(logical, bytes);
            }
            if wanted.is_empty() {
                return Ok((captured, bytes_by_path));
            }
        }
    }
    Ok((captured, bytes_by_path))
}

fn discovery_selected_with_policy(
    root: &Path,
    data_dir: &Path,
    selected: Option<Vec<String>>,
    policy: Option<airk_core::source_policy::SourcePolicy>,
    remembered: &remembered_folders::RememberedFolders,
) -> impl Iterator<Item = Result<ignore::DirEntry>> {
    discovery_selected_with_controls(root, data_dir, selected, policy, remembered, None, None)
}

fn discovery_selected_with_controls(
    root: &Path,
    data_dir: &Path,
    selected: Option<Vec<String>>,
    policy: Option<airk_core::source_policy::SourcePolicy>,
    remembered: &remembered_folders::RememberedFolders,
    controls: Option<std::sync::Arc<control_snapshot::ControlSnapshot>>,
    examiner: Option<repository_discovery::SharedExaminer>,
) -> impl Iterator<Item = Result<ignore::DirEntry>> {
    discovery_walk(
        root, data_dir, selected, policy, remembered, controls, examiner, None,
    )
    .0
}

/// The protected walker of one root, which keeps what it captured.
type Walker = std::sync::Arc<std::sync::Mutex<policy_ignore::ProtectedIgnore>>;

/// One root's walk, and its protected walker if it has one. A folder with
/// permanent restrictions or a control snapshot is walked by the protected
/// walker. So is one without them when `stamping` is given, for file checks:
/// that walk then ends with [`policy_ignore::WalkRepeated`] if it withholds a
/// branch or refuses, and its caller repeats it as the ordinary walk.
#[allow(clippy::too_many_arguments)]
fn discovery_walk(
    root: &Path,
    data_dir: &Path,
    selected: Option<Vec<String>>,
    policy: Option<airk_core::source_policy::SourcePolicy>,
    remembered: &remembered_folders::RememberedFolders,
    controls: Option<std::sync::Arc<control_snapshot::ControlSnapshot>>,
    examiner: Option<repository_discovery::SharedExaminer>,
    stamping: Option<&file_checks::Environment>,
) -> (
    impl Iterator<Item = Result<ignore::DirEntry>> + use<>,
    Option<Walker>,
) {
    let data_dir = data_dir.to_path_buf();
    let filter_examiner = examiner.clone();
    let remembered = remembered.clone();
    if let Some(examiner) = &examiner {
        examiner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remember(&remembered);
    }
    let ordering_root = root.to_path_buf();
    let credential_root = root.to_path_buf();
    let policy_root = root.to_path_buf();
    // ignore's filter is boolean. Retain an unsupported comparison/probe and
    // surface it through the iterator; pruning cannot become a successful scan.
    // Walk exempts its root from filter_entry and reads that root's ignore
    // controls before yielding it. Qualify it before the first call to next.
    let initial = (|| -> Result<bool> {
        source_scope::require_source_root(root)?;
        let Some(policy) = &policy else {
            return Ok(true);
        };
        let root_text = root.to_str().context("non-UTF-8 policy root")?;
        if !permanent_policy::allows_checked(policy, root_text, "", true)? {
            return Ok(false);
        }
        permanent_policy::qualify_discovery_directory(policy, root_text, "")?;
        Ok(true)
    })();
    let root_blocked = matches!(initial, Ok(false));
    let failure = std::sync::Arc::new(std::sync::Mutex::new(initial.err()));
    let filter_failure = failure.clone();
    let restricted = controls.is_some() || policy.as_ref().is_some_and(permanent_policy::restricts);
    // Without restrictions, the protected walker stands in for the ordinary
    // walk only while it admits the same files: anything it withholds or
    // refuses ends the walk for the caller to repeat it.
    let stamped = !restricted && stamping.is_some();
    let repeated = move |error: anyhow::Error| {
        if stamped {
            error.context(policy_ignore::WalkRepeated)
        } else {
            error
        }
    };
    let protected = if (restricted || stamped)
        && !root_blocked
        && failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none()
    {
        let native;
        let environment = match stamping {
            Some(environment) => environment,
            None => {
                native = file_checks::Environment::native();
                &native
            }
        };
        let captured = match controls {
            Some(controls) => policy_ignore::ProtectedIgnore::tracked(
                root,
                policy.as_ref(),
                &remembered,
                controls,
            ),
            None => {
                policy_ignore::ProtectedIgnore::new(root, policy.as_ref(), &remembered, environment)
            }
        };
        match captured {
            Ok(matcher) => Some(std::sync::Arc::new(std::sync::Mutex::new(matcher))),
            Err(error) => {
                *failure
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(repeated(error));
                None
            }
        }
    } else {
        None
    };
    let walker = protected.clone();
    let restricted = restricted || stamped;
    let credentials = std::sync::Mutex::new(if restricted {
        source_scope::CredentialDefaults::guarded(root)
    } else {
        source_scope::CredentialDefaults::new(root)
    });
    let selected = selected.map(|paths| {
        paths
            .into_iter()
            .map(|path| root.join(path))
            .collect::<Vec<_>>()
    });
    let mut base = if restricted {
        let mut builder = ignore::WalkBuilder::new(root);
        builder
            .require_git(false)
            .hidden(false)
            .follow_links(false)
            .parents(false)
            .ignore(false)
            .git_ignore(false)
            .git_global(false)
            .git_exclude(false);
        builder
    } else {
        source_scope::builder(root)
    };
    let blocked = root_blocked
        || failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some();
    let walk_builder = base
        .sort_by_file_path(move |left, right| {
            let rank = |path: &Path| {
                priority::agent_path_priority(
                    &path
                        .strip_prefix(&ordering_root)
                        .unwrap_or(path)
                        .to_string_lossy()
                        .replace('\\', "/"),
                )
            };
            rank(left).cmp(&rank(right)).then_with(|| left.cmp(right))
        })
        .filter_entry(move |entry| {
            // A bounded exact-input walk needs no policy probes or controls for
            // unrelated siblings. Hard exclusions and selected ancestry are
            // independent rejection proofs before native policy qualification.
            if entry.depth() != 0
                && (excluded(&entry.file_name().to_string_lossy())
                    || entry.path().starts_with(&data_dir)
                    || selected.as_ref().is_some_and(|paths| {
                        !paths.iter().any(|path| path.starts_with(entry.path()))
                    }))
            {
                return false;
            }
            if let Some(policy) = &policy {
                let invalid = |reason: &'static str| {
                    *filter_failure
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(
                        native_name_boundary::NativeNameBoundaryUnavailable::new(reason).into(),
                    );
                    false
                };
                let Some(root) = policy_root.to_str() else {
                    return invalid("non_utf8_root");
                };
                let Ok(relative) = entry.path().strip_prefix(&policy_root) else {
                    return invalid("outside_source_root");
                };
                let Some(relative) = relative.to_str() else {
                    return invalid("non_utf8_locator");
                };
                let relative = relative.replace('\\', "/");
                let directory = entry.file_type().is_some_and(|kind| kind.is_dir());
                let decision = (|| -> Result<bool> {
                    let allowed =
                        permanent_policy::allows_checked(policy, root, &relative, directory)?;
                    if allowed {
                        if directory {
                            permanent_policy::qualify_discovery_directory(policy, root, &relative)?;
                        } else {
                            permanent_policy::qualify(policy, root, &relative, false)?;
                        }
                    }
                    // An excluded folder stays out under every name and place, and
                    // nothing of it, not even its ignore files, was read yet.
                    let stays_out = directory
                        && remembered.walked(&policy_root, &relative, entry.path(), !allowed)?;
                    Ok(allowed && !stays_out)
                })();
                match decision {
                    Ok(true) => (),
                    Ok(false) => return false,
                    Err(error) => {
                        *filter_failure
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error);
                        return false;
                    }
                }
            }
            let name = entry.file_name().to_string_lossy();
            entry.depth() == 0
                || (!excluded(&name)
                    && !entry.path().starts_with(&data_dir)
                    && selected.as_ref().is_none_or(|paths| {
                        paths.iter().any(|path| path.starts_with(entry.path()))
                    })
                    && entry
                        .path()
                        .strip_prefix(&credential_root)
                        .is_ok_and(|relative| {
                            let directory = entry.file_type().is_some_and(|kind| kind.is_dir());
                            let mut credentials = credentials
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if let Some(protected) = &protected {
                                let mut protected = protected
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                                // The walk may ask about more siblings before it
                                // reports a failure. The first one names the cause.
                                let refuse = |error: anyhow::Error| {
                                    filter_failure
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                                        .get_or_insert_with(|| repeated(error));
                                    false
                                };
                                match protected.decision(relative, directory) {
                                    Ok(policy_ignore::Decision::Ignore) => false,
                                    Ok(policy_ignore::Decision::Withheld) if stamped => {
                                        refuse(policy_ignore::WalkRepeated.into())
                                    }
                                    Ok(policy_ignore::Decision::Withheld) => {
                                        // The marker appeared after the directory was
                                        // admitted and before its rules were read.
                                        if let (Some(examiner), Some(branch)) =
                                            (&filter_examiner, protected.branch_of(entry.path()))
                                        {
                                            repository_discovery::lock(examiner).withhold(branch);
                                        }
                                        false
                                    }
                                    Ok(decision) => {
                                        let admitted = !credentials.excluded_with_whitelist(
                                            relative,
                                            directory,
                                            decision == policy_ignore::Decision::Whitelist,
                                        );
                                        if !admitted || !directory {
                                            return admitted;
                                        }
                                        // A branch whose own rules cannot be established
                                        // is never entered. Its siblings are unaffected.
                                        match protected.withholds(entry.path()) {
                                            Ok(false) => true,
                                            Ok(true) if stamped => {
                                                refuse(policy_ignore::WalkRepeated.into())
                                            }
                                            Ok(true) => {
                                                if let Some(examiner) = &filter_examiner {
                                                    repository_discovery::lock(examiner)
                                                        .withhold(entry.path());
                                                }
                                                false
                                            }
                                            Err(error) => refuse(error),
                                        }
                                    }
                                    Err(error) => refuse(error),
                                }
                            } else {
                                !restricted && !credentials.excluded(relative, directory)
                            }
                        }))
        });
    let mut walk = (!blocked).then(|| walk_builder.build());
    let mut stopped = root_blocked;
    let mut first = true;
    let walk = std::iter::from_fn(move || {
        if stopped {
            return None;
        }
        if first {
            first = false;
            if let Some(error) = failure
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
            {
                stopped = true;
                return Some(Err(error));
            }
        }
        let next = walk.as_mut()?.next();
        if let Some(error) = failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            stopped = true;
            return Some(Err(error));
        }
        if let (Some(examiner), Some(Ok(entry))) = (&examiner, &next)
            && entry.file_type().is_some_and(|kind| kind.is_dir())
        {
            repository_discovery::lock(examiner).directory(entry.path());
        }
        next.map(|entry| entry.map_err(Into::into))
    });
    (walk, walker)
}

fn read_source(
    root: &Path,
    path: &Path,
    remembered: &remembered_folders::RememberedFolders,
) -> Result<Vec<u8>> {
    read_source_with_budget(root, path, MAX_FILE_BYTES + 1, remembered)
}

/// Explicit extraction still respects normal ignore rules and source boundaries.
pub fn read_selected_source(root: &Path, data_dir: &Path, relative: &str) -> Result<Vec<u8>> {
    read_selected_source_with_policy(
        root,
        data_dir,
        relative,
        None,
        &remembered_folders::RememberedFolders::none(),
    )
}

pub fn read_selected_source_with_policy(
    root: &Path,
    data_dir: &Path,
    relative: &str,
    policy: Option<&airk_core::source_policy::SourcePolicy>,
    remembered: &remembered_folders::RememberedFolders,
) -> Result<Vec<u8>> {
    semantic::validate_path(relative)?;
    let root = root.canonicalize()?;
    source_scope::require_source_root(&root)?;
    if let Some(policy) = policy {
        let native_root = root.to_str().context("non-UTF-8 policy root")?;
        ensure!(
            permanent_policy::allows_checked(policy, native_root, relative, false)?,
            "selected source is permanently excluded"
        );
        permanent_policy::qualify_source_access(policy, native_root, relative)?;
    }
    let data_dir = data_dir.canonicalize()?;
    let expected = root.join(relative);
    for (visited, entry) in discovery_selected_with_policy(
        &root,
        &data_dir,
        Some(vec![relative.into()]),
        policy.cloned(),
        remembered,
    )
    .enumerate()
    {
        ensure!(
            visited < MAX_DISCOVERY_ENTRIES,
            "selected source discovery budget exhausted"
        );
        let entry = entry?;
        if entry.path() == expected {
            ensure!(
                entry.file_type().is_some_and(|kind| kind.is_file()),
                "selected source is not a regular file"
            );
            let bytes = read_source(&root, &expected, remembered)?;
            ensure!(
                bytes.len() <= MAX_FILE_BYTES,
                "selected source exceeds file limit"
            );
            return Ok(bytes);
        }
    }
    anyhow::bail!("selected source is missing or excluded by source discovery policy")
}

fn read_source_with_budget(
    root: &Path,
    path: &Path,
    remaining: usize,
    remembered: &remembered_folders::RememberedFolders,
) -> Result<Vec<u8>> {
    source_read::read(root, path, MAX_FILE_BYTES, remaining, remembered)
}

/// Hard exclusions apply to every path component and cannot be re-included.
pub fn excluded(name: &str) -> bool {
    build_excluded(name) || sensitive_name(name)
}

/// The hard exclusions for repository, build and dependency folders.
pub fn build_excluded(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git" | ".airk" | "node_modules" | "target" | ".venv" | "__pycache__"
    )
}

/// The hard exclusions for credential folders, environment files and keys.
pub fn sensitive_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), ".aws" | ".ssh" | ".env")
        || name.starts_with(".env.")
        || name.ends_with(".pem")
        || name.ends_with(".key")
}

pub fn chunk(text: &str) -> Vec<Chunk> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    lines
        .chunks(40)
        .enumerate()
        .map(|(i, lines)| Chunk {
            start_line: i * 40 + 1,
            end_line: i * 40 + lines.len(),
            text: lines.concat(),
            location: DocumentLocation::Lines {
                start: i * 40 + 1,
                end: i * 40 + lines.len(),
            },
        })
        .collect()
}

#[cfg(test)]
mod scan_budget_tests {
    use super::*;

    #[test]
    fn scan_and_inventory_report_unsupported_pdf_beside_supported_text() -> Result<()> {
        use adapters::profile::{ExtractionPolicy, RuleMatch, SelectionRule};
        use inventory::{Eligibility, Entry, Inventory, InventoryLimits};

        const PDF: &[u8] = include_bytes!("../../../fixtures/split/agent_document/policy.pdf");
        const PDF_PATH: &str = "policy.PdF";
        const TEXT_PATH: &str = "neighbor.txt";
        const TEXT: &str = "This supported source stays searchable.\n";
        const BROKEN_OFFICE: &str = "broken.docx";
        const MALFORMED: &[u8] = b"not a ZIP archive";
        assert!(matches!(
            documents::extract(PDF_PATH, PDF),
            Err(error) if error.to_string() == "PDF indexing is unsupported"
        ));
        let root = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        let empty = Snapshot::empty(root.path().canonicalize()?.to_string_lossy().into_owned());

        std::fs::write(root.path().join(TEXT_PATH), TEXT)?;
        let (mut previous, _) = scan(root.path(), data.path(), &empty)?;
        let hash = format!("{:x}", Sha256::digest(PDF));
        let mut old = previous.artifacts.remove(TEXT_PATH).expect("neighbor");
        old.path = PDF_PATH.into();
        old.content_hash = hash.clone();
        old.bytes = PDF.len();
        previous.artifacts.insert(PDF_PATH.into(), old);
        std::fs::write(root.path().join(PDF_PATH), PDF)?;
        std::fs::write(root.path().join(BROKEN_OFFICE), MALFORMED)?;

        let policy = ExtractionPolicy {
            retained_profile: None,
            legacy_fallback_detail: None,
            detail: None,
            version: 1,
            rules: vec![SelectionRule {
                selector: RuleMatch::Exact {
                    path: PDF_PATH.into(),
                },
                case_sensitive: true,
                adapter_id: "text".into(),
            }],
        };
        let (next, report, observed) = scan_payloads_with_execution(
            root.path(),
            data.path(),
            &previous,
            &previous.roots,
            ScanLimits::default(),
            &policy,
            false,
            ExtractionExecution {
                workers: 2,
                ..Default::default()
            },
            |request| {
                assert_ne!(request.path, PDF_PATH, "retired PDF reached reuse");
                Ok(None)
            },
            |_, artifact, _, _| {
                assert_eq!(artifact.path, TEXT_PATH);
                Ok(artifact.clone())
            },
        )?;
        assert_eq!((report.indexed, report.reused, report.removed), (1, 0, 1));
        assert_eq!(report.skipped.len(), 2);
        let pdf = report
            .skipped
            .iter()
            .find(|skip| skip.path == PDF_PATH)
            .expect("PDF skip");
        assert_eq!(pdf.code.as_deref(), Some("unsupported_format"));
        assert_eq!(pdf.reason, "PDF indexing is unsupported");
        let office = report
            .skipped
            .iter()
            .find(|skip| skip.path == BROKEN_OFFICE)
            .expect("Office skip");
        assert_eq!(office.code.as_deref(), Some("extraction_failed"));
        assert_eq!(
            observed.disappeared.get(PDF_PATH),
            Some(&observations::DisappearanceCause::Unsupported)
        );
        // The PDF is left out by its format and is never opened.
        assert_eq!(
            observed.usage.source_read_bytes,
            TEXT.len() + MALFORMED.len()
        );
        assert_eq!(next.artifacts.len(), 1);
        assert_eq!(next.artifacts[TEXT_PATH].chunks[0].text, TEXT);
        assert!(next.generation > previous.generation);

        let cached = Inventory {
            entries: BTreeMap::from([(
                PDF_PATH.into(),
                Entry {
                    content_hash: hash,
                    bytes: PDF.len(),
                    extracted_bytes: 1,
                    eligibility: Eligibility::Eligible,
                    budget_exceeded: false,
                },
            )]),
            ..Default::default()
        };
        for snapshot in [&previous, &next] {
            let inventory = inventory::scan(
                root.path(),
                data.path(),
                snapshot,
                Some(&cached),
                InventoryLimits::default(),
            )?;
            assert!(inventory.complete);
            let pdf = &inventory.entries[PDF_PATH];
            assert_eq!(pdf.eligibility, Eligibility::Unsupported);
            assert_eq!(pdf.extracted_bytes, 0);
            assert_eq!(
                inventory.entries[TEXT_PATH].eligibility,
                Eligibility::Eligible
            );
            assert_eq!(
                inventory.entries[BROKEN_OFFICE].eligibility,
                Eligibility::ExtractionFailed
            );
        }
        assert_eq!(std::fs::read(root.path().join(PDF_PATH))?, PDF);
        assert_eq!(std::fs::read(root.path().join(TEXT_PATH))?, TEXT.as_bytes());
        Ok(())
    }

    #[test]
    fn selection_warnings_survive_reuse_without_replacing_native_parse_status() -> Result<()> {
        let root = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        std::fs::write(root.path().join("original.h"), "int original(\n")?;
        let empty = Snapshot::empty(root.path().canonicalize()?.to_string_lossy().into_owned());
        let (first, cold) = scan(root.path(), data.path(), &empty)?;
        assert_eq!(cold.selection_diagnostics.len(), 1);
        assert!(
            cold.selection_diagnostics[0]
                .reason
                .contains("selected adapter c")
        );
        assert!(cold.skipped.is_empty());
        assert_eq!(first.artifacts["original.h"].parse_status, "partial-syntax");
        let (second, warm) = scan(root.path(), data.path(), &first)?;
        assert_eq!(warm.reused, 1);
        assert_eq!(warm.selection_diagnostics.len(), 1);
        assert_eq!(
            second.artifacts["original.h"].parse_status,
            first.artifacts["original.h"].parse_status
        );
        assert_eq!(
            warm.selection_diagnostics[0].reason,
            cold.selection_diagnostics[0].reason
        );
        Ok(())
    }

    #[test]
    fn selected_profile_precedes_reuse_and_full_rebuild_bypasses_lookup() -> Result<()> {
        use adapters::profile::{ExtractionPolicy, RuleMatch, SelectionRule};
        let root = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        std::fs::write(
            root.path().join("header.h"),
            "class Widget { public: void run() {} };\n",
        )?;
        std::fs::write(root.path().join("stable.rs"), "fn stable() {}\n")?;
        let empty = Snapshot::empty(root.path().canonicalize()?.to_string_lossy().into_owned());
        let (previous, _) = scan(root.path(), data.path(), &empty)?;
        assert_eq!(previous.artifacts["header.h"].language, "c");
        let policy = ExtractionPolicy {
            retained_profile: None,
            legacy_fallback_detail: None,
            detail: None,
            version: 1,
            rules: vec![SelectionRule {
                selector: RuleMatch::Scoped {
                    prefix: String::new(),
                    suffix: Some(".h".into()),
                    basename: None,
                },
                case_sensitive: true,
                adapter_id: "cpp".into(),
            }],
        };
        let mut calls = 0;
        let (next, report) = scan_streaming_v2_with_budgets(
            root.path(),
            data.path(),
            &previous,
            &BTreeMap::new(),
            ScanLimits::default(),
            &policy,
            false,
            |path, hash, profile| {
                calls += 1;
                let old = &previous.artifacts[path];
                assert_eq!(old.content_hash, hash.to_string());
                if path == "header.h" {
                    assert_eq!(profile.language, "cpp");
                }
                Ok((adapters::legacy::legacy_profile(old)? == *profile).then(|| old.clone()))
            },
            |_, artifact, _| Ok(artifact.clone()),
        )?;
        assert_eq!(calls, 2);
        assert_eq!((report.indexed, report.reused), (1, 1));
        assert_eq!(next.artifacts["header.h"].language, "cpp");
        assert!(
            next.artifacts["header.h"]
                .facts
                .iter()
                .any(|fact| fact.name == "Widget" && fact.syntax_kind == "class_specifier")
        );
        let (_, rebuilt) = scan_streaming_v2_with_budgets(
            root.path(),
            data.path(),
            &next,
            &BTreeMap::new(),
            ScanLimits::default(),
            &policy,
            true,
            |_, _, _| anyhow::bail!("full rebuild must not read cache"),
            |_, artifact, _| Ok(artifact.clone()),
        )?;
        assert_eq!((rebuilt.indexed, rebuilt.reused), (2, 0));
        assert!(
            scan_streaming_v2_with_budgets(
                root.path(),
                data.path(),
                &next,
                &BTreeMap::new(),
                ScanLimits::default(),
                &policy,
                false,
                |_, _, _| anyhow::bail!("corrupt verified cache"),
                |_, artifact, _| Ok(artifact.clone())
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn unsupported_sources_consume_raw_read_budget_without_partial_success() -> Result<()> {
        let root = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        std::fs::write(root.path().join("one.bin"), [0, 0])?;
        std::fs::write(root.path().join("two.bin"), [0, 0])?;
        let mut previous =
            Snapshot::empty(root.path().canonicalize()?.to_string_lossy().into_owned());
        previous.generation = 7;
        let error = scan_with_limits(root.path(), data.path(), &previous, 100, 3)
            .expect_err("raw read budget");
        assert!(error.to_string().contains("raw source read budget"));
        let (snapshot, report) = scan_with_limits(root.path(), data.path(), &previous, 100, 4)?;
        assert_eq!(snapshot.generation, 7);
        assert_eq!(report.skipped.len(), 2);
        assert_eq!(
            report.source_bytes, 0,
            "eligible byte accounting stays independent"
        );
        File::create(root.path().join("oversized.bin"))?.set_len((MAX_FILE_BYTES + 1) as u64)?;
        let (_, report) = scan_with_limits(root.path(), data.path(), &previous, 100, 4)?;
        assert_eq!(
            report.skipped.len(),
            3,
            "known oversized sources require no read budget"
        );
        Ok(())
    }

    #[test]
    fn directory_only_trees_consume_discovery_budget() -> Result<()> {
        let root = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        std::fs::create_dir_all(root.path().join("one/two/three"))?;
        let previous = Snapshot::empty(root.path().canonicalize()?.to_string_lossy().into_owned());
        let error = scan_with_limits(root.path(), data.path(), &previous, 2, 0)
            .expect_err("directory budget");
        assert!(error.to_string().contains("discovery entry budget"));
        // Four walk entries plus the two charged root-binding checks.
        assert!(scan_with_limits(root.path(), data.path(), &previous, 5, 0).is_err());
        assert!(scan_with_limits(root.path(), data.path(), &previous, 6, 0).is_ok());
        Ok(())
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Production adapters keep the current request gate until evidence is materialized.
use crate::{FileInfo, Kernel, Status};
use airk_core::evidence::RevisionEnvelope;
use airk_core::identity::RevisionToken;
use airk_core::{Artifact, FactsResponse, SearchQuery, SearchResponse, Snapshot};
use airk_store::current::{CurrentRead, CurrentScope, CurrentToken, postings::Lookup};
use anyhow::{Context, Result, ensure};
use std::{ops::RangeInclusive, sync::Arc};

/// Selection is resolved after the same strict source/extraction checks as before.
#[derive(Clone, Copy)]
pub(crate) enum LineSelection {
    Range {
        start: usize,
        end: usize,
    },
    Context {
        line: usize,
        before: usize,
        after: usize,
        /// Conditional context historically uses the maximum chunk end.
        maximum_end: bool,
    },
}
impl LineSelection {
    fn range(self, lines: usize) -> Result<(usize, usize)> {
        match self {
            Self::Range { start, end } => Ok((start, end)),
            Self::Context {
                line,
                before,
                after,
                ..
            } => {
                ensure!(line > 0 && line <= lines, "line is outside indexed source");
                Ok((
                    line.saturating_sub(before).max(1),
                    line.saturating_add(after).min(lines),
                ))
            }
        }
    }
}

/// The lines of one span of a file, and how many lines the whole file has.
pub(crate) struct CodeLines {
    pub(crate) language: String,
    pub(crate) content_hash: String,
    pub(crate) lines: Vec<CodeLine>,
    pub(crate) total: usize,
}

pub(crate) struct CodeLine {
    pub(crate) text: String,
    /// The original locator, where a line number is not one.
    pub(crate) native: Option<airk_core::DocumentLocation>,
}

/// Lines of a file that are passed over between two looks at the clock.
const LINES_PER_CHECK: usize = 1024;

/// One line more was passed over, of a file whose lines are not worth a look
/// at the clock each.
fn passed(line: usize, stopped: &dyn Fn() -> bool) -> Result<()> {
    ensure!(
        !line.is_multiple_of(LINES_PER_CHECK) || !stopped(),
        "the read of the lines ran out of time"
    );
    Ok(())
}

/// The lines of `span` in a file's saved text, and how many lines there are.
fn saved_lines(
    text: &str,
    span: &RangeInclusive<usize>,
    stopped: &dyn Fn() -> bool,
) -> Result<(Vec<CodeLine>, usize)> {
    let (mut lines, mut total) = (Vec::new(), 0);
    for line in text.lines() {
        total += 1;
        passed(total, stopped)?;
        if span.contains(&total) {
            lines.push(CodeLine {
                text: line.into(),
                native: None,
            });
        }
    }
    Ok((lines, total))
}

/// The same from a file's passages. A line longer than one passage continues
/// at the start of the next, and a line that no passage holds is empty.
fn joined_lines(
    artifact: &Artifact,
    span: &RangeInclusive<usize>,
    stopped: &dyn Fn() -> bool,
) -> Result<(Vec<CodeLine>, usize)> {
    let mut lines: Vec<CodeLine> = Vec::new();
    let (mut total, mut pieces, mut open) = (0, 0, false);
    for chunk in &artifact.chunks {
        let native = match &chunk.location {
            airk_core::DocumentLocation::Lines { .. } => None,
            native => Some(native),
        };
        for (offset, piece) in chunk.text.split_inclusive('\n').enumerate() {
            pieces += 1;
            passed(pieces, stopped)?;
            let number = chunk.start_line + offset;
            let text = piece.trim_end_matches('\n');
            if number == total && open {
                if span.contains(&number)
                    && let Some(line) = lines.last_mut()
                {
                    line.text.push_str(text);
                }
            } else if number > total {
                // The lines before this one that no passage holds.
                for _ in (total + 1).max(*span.start())..number.min(span.end().saturating_add(1)) {
                    lines.push(CodeLine {
                        text: String::new(),
                        native: native.cloned(),
                    });
                }
                if span.contains(&number) {
                    lines.push(CodeLine {
                        text: text.into(),
                        native: native.cloned(),
                    });
                }
                total = number;
            } else {
                // Another passage already holds this line.
                continue;
            }
            open = !piece.ends_with('\n');
        }
    }
    for line in &mut lines {
        if line.text.ends_with('\r') {
            line.text.pop();
        }
    }
    Ok((lines, total))
}

pub(crate) fn revision(token: CurrentToken) -> RevisionToken {
    RevisionToken {
        incarnation: token.incarnation,
        generation: token.sequence,
        revision: token.digest,
    }
}

pub(crate) fn envelope(read: &CurrentRead) -> Result<RevisionEnvelope> {
    Ok(RevisionEnvelope::new(
        read.head().scope.collection.clone(),
        revision(read.token()?),
    ))
}

/// One admitted member call owns the transaction until its last handler clone settles.
#[derive(Default)]
pub(crate) struct RequestPublication(std::sync::Mutex<Option<Arc<CurrentRead>>>);

/// Whether source work needs a person. An unwatched folder is a normal choice,
/// so it stays `ok`; its freshness says what is not known.
///
/// A caller who may not see the whole folder is told nothing here. Health that
/// moved with the folder's work would reveal what its freshness withholds.
fn health(
    freshness: &airk_core::index_freshness::FolderFreshness,
    discovery_failed: bool,
) -> &'static str {
    use airk_core::index_freshness::{
        FreshnessCoverage, FreshnessReason as Reason, IndexFreshness as State,
    };
    if freshness.describes == FreshnessCoverage::Selection {
        return "unknown";
    }
    if discovery_failed {
        return "needs_attention";
    }
    match (freshness.state, freshness.reason) {
        (State::Refreshing, _) => "updating",
        (_, Some(Reason::ReconciliationFailed | Reason::ReconciliationInterrupted)) => {
            "needs_attention"
        }
        (_, Some(Reason::Paused)) => "paused",
        (State::ChangesDetected, _) | (_, Some(Reason::ReconciliationPending)) => "updating",
        (State::Unknown, Some(Reason::FilesInUse)) => "needs_attention",
        (
            State::Unknown,
            Some(Reason::NeverIndexed | Reason::WatchGap | Reason::EvidenceUnavailable) | None,
        ) => "unknown",
        (State::Current, _) | (State::Unknown, Some(Reason::Unwatched | Reason::Polled)) => "ok",
    }
}

struct SearchPresentation<'a> {
    node: &'a airk_core::SearchNodeFilter,
    navigation: bool,
}

impl Kernel {
    /// A readiness check reads the published scalar metadata, never imported fact
    /// payloads, model files, source files, or the vector graph itself.
    pub fn status_summary(&self) -> Result<serde_json::Value> {
        self.status_summary_with_phases(|_| {})
    }

    /// The internal member owner can observe phases without adding wire data.
    pub fn status_summary_with_phases(
        &self,
        mark: impl Fn(&'static str),
    ) -> Result<serde_json::Value> {
        mark("status_source_policy_started");
        self.require_source_policy_scope()?;
        let source_policy = self.source_policy_observation()?;
        let retired = self.retired_vector_inputs()?;
        let blocked = |error| {
            self.attach_rebuild_observation(serde_json::json!({
                "schema": crate::INDEX_STATUS_SCHEMA,
                "version": env!("CARGO_PKG_VERSION"),
                "health": "needs_attention",
                "index_state": "unavailable",
                "collection": self.collection,
                "generation": null,
                "publication": null,
                "files": null,
                "chunks": null,
                "source_policy": source_policy,
                "freshness": self.unavailable_freshness(None),
                "discovery_readiness": {"state":"unknown"},
                "retired_vector_inputs": retired,
                "index_error": error,
            }))
        };
        if self.source_policy_for_work().is_err() {
            return blocked(crate::SourcePolicyReadUnavailable.receipt()["error"].clone());
        }
        mark("status_publication_reader_started");
        let read = match self.metadata_reader() {
            Ok(read) => read,
            Err(error) if error.is::<airk_store::index::IncompatibleIndex>() => {
                return blocked(airk_core::readiness::IncompatibleIndex.receipt()["error"].clone());
            }
            Err(error) => return Err(error),
        };
        mark("status_publication_reader_finished");
        self.require_index_metadata(&read)?;
        let state = read
            .collection_state()?
            .context("current collection configuration missing")?;
        mark("status_collection_metadata_finished");
        let discovery = super::progress::readiness_with_state(&read, &self.store, &state)?;
        let freshness = self.read_freshness(Some(&read), None, None);
        let health = health(
            &freshness,
            discovery.state == airk_core::readiness::DiscoveryState::Failed,
        );
        let mut result = serde_json::json!({
            "schema":crate::INDEX_STATUS_SCHEMA, "version":env!("CARGO_PKG_VERSION"),
            "health":health, "index_state":"available", "collection":self.collection,
            "generation":read.head().sequence, "publication":{"token":envelope(&read)?.token},
            "files":state.counts.files, "chunks":state.counts.chunks,
            "freshness":freshness,
            "discovery_readiness":{"state":discovery.state}, "retired_vector_inputs":retired,
        });
        if let Some(source_policy) = source_policy {
            result["source_policy"] = source_policy;
        }
        if let Some(omissions) = self.index_omissions(&read, &state.configuration.roots) {
            result["omissions"] = serde_json::to_value(omissions)?;
        }
        if let Some(left_out) = self.left_out_for_size()? {
            result["left_out_for_size"] = serde_json::to_value(left_out)?;
        }
        if let Some(generated) = self.generated_files_status(&read, &state.configuration)? {
            result["generated_files"] = serde_json::to_value(generated)?;
        }
        if let Some(legacy) = crate::legacy_adoption::current_observation(&self.store, &read)? {
            result["legacy_adoption"] = legacy.observation;
        }
        mark("status_rebuild_observation_started");
        let result = self.attach_rebuild_observation(result);
        mark("status_rebuild_observation_finished");
        result
    }

    /// Record presence at the service-owned runtime root during project open.
    pub fn with_retired_runtime_models(mut self, runtime: &std::path::Path) -> Self {
        self.retired_runtime_models =
            std::fs::symlink_metadata(runtime.join("model-files-1.4")).is_ok();
        self
    }

    // These are fixed ownership-relative names. Presence reports the retired input
    // without opening it, including a damaged file or a dangling link.
    pub(crate) fn retired_vector_inputs(&self) -> Result<Vec<&'static str>> {
        if self.scoped_read_fingerprint()?.is_some() {
            return Ok(Vec::new());
        }
        let mut inputs = airk_store::reset::retired_vector_assets(self.store.directory())?;
        if let Some(collection) = &self.service_collection {
            inputs.extend(collection.retained_retired_vector_assets()?);
        }
        match std::fs::symlink_metadata(self.data_root.join("models/local")) {
            Ok(_) => inputs.push("models/local"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        if self.retired_runtime_models {
            inputs.push("model-files-1.4");
        }
        inputs.sort_unstable();
        inputs.dedup();
        Ok(inputs)
    }

    pub fn maintain_current(&self) -> Result<airk_store::current::maintenance::ReclamationReport> {
        let scope = self.current_scope()?.context("workspace is not indexed")?;
        let writer = self.store.lock()?;
        self.store.reclaim_current_objects(&writer, &scope)
    }

    pub(crate) fn current_scope(&self) -> Result<Option<CurrentScope>> {
        self.store.current_scope(&self.root_id(), &self.collection)
    }

    /// Bind nested reads and response rendering to this scoped call's first publication.
    /// Live-only operations and refused acquisitions keep no transaction.
    pub fn for_scoped_read_request(&self) -> Result<Self> {
        ensure!(
            self.scoped_read_fingerprint()?.is_some(),
            airk_core::scoped_reads::ScopeReadRefused
        );
        let mut request = if self.service_collection.is_some() && self.service_selection.is_none() {
            self.refresh_service_snapshot()?
        } else {
            self.clone()
        };
        request
            .request_publication
            .get_or_insert_with(Default::default);
        Ok(request)
    }

    pub(crate) fn current_reader(&self) -> Result<Arc<CurrentRead>> {
        let Some(publication) = &self.request_publication else {
            return self.open_current_reader();
        };
        let mut pinned = publication
            .0
            .lock()
            .map_err(|_| airk_core::scoped_reads::ScopeReadRefused)?;
        if let Some(reader) = pinned.as_ref() {
            reader.token()?;
            return Ok(reader.clone());
        }
        let reader = self.open_current_reader()?;
        *pinned = Some(reader.clone());
        Ok(reader)
    }

    fn open_current_reader(&self) -> Result<Arc<CurrentRead>> {
        self.store.require_current_runtime_format()?;
        let scope = self
            .current_scope()?
            .context(crate::WORKSPACE_NOT_INDEXED)?;
        match self.store.current_read(&scope) {
            Ok(read) => self.attach_private_read(read),
            Err(error) => {
                if let Some(authority) = error.downcast_ref::<airk_store::current::collection::RefusedPublicationAuthority>() {
                    self.require_source_policy_scope()?;
                    if let Some(policy) = self.source_policy_digest()? {
                        ensure!(Some(policy) == authority.source_policy_digest, crate::SourcePolicyReadUnavailable);
                    }
                    if let Some(session) = &self.read_scope {
                        session.require_refused_publication(&scope.root, &authority.roots, false)?;
                    }
                }
                Err(error)
            }
        }
    }

    /// A bounded compact scan projection, never a persisted snapshot or a live-source read.
    pub(crate) fn current_scan_projection(&self, read: &CurrentRead) -> Result<Snapshot> {
        self.require_unrestricted_read()?;
        let mut snapshot = Snapshot::empty(self.root_id());
        snapshot.collection = self.collection.clone();
        snapshot.generation = read.head().sequence;
        snapshot.storage_format = 120;
        snapshot.persistent_indexes = true;
        if let Some(state) = read.collection_state()? {
            snapshot.roots = state.configuration.roots;
            snapshot.extractor_version = state.configuration.extractor_version;
            snapshot.embedding_model = state
                .configuration
                .model
                .map(|m| m.pipeline_digest.to_string());
        }
        let mut after = None;
        let mut bytes = 0usize;
        loop {
            let page = read.lookup_paths(Lookup::Files, "", after.as_deref(), 256)?;
            for path in page.paths {
                let artifact = read
                    .artifact(&path)?
                    .context("current inventory artifact missing")?;
                bytes = bytes
                    .checked_add(serde_json::to_vec(&artifact)?.len())
                    .context("current inventory overflow")?;
                ensure!(
                    bytes <= 512 << 20 && snapshot.artifacts.len() < 100_000,
                    "current inventory admission exceeded"
                );
                snapshot.artifacts.insert(path, artifact);
            }
            after = page.next_after;
            if after.is_none() {
                break;
            }
        }
        if let Some(analysis) = read.analysis(&self.store)? {
            snapshot.analysis = Some(analysis.manifest);
            snapshot.imported_facts = analysis.facts;
            snapshot.imported_relationships = analysis.relationships;
        }
        Ok(snapshot)
    }

    fn metadata_reader(&self) -> Result<Arc<CurrentRead>> {
        match self.current_reader() {
            Err(error) => {
                if let Some(session) = &self.read_scope
                    && let Some(authority) = error.downcast_ref::<airk_store::current::collection::RefusedPublicationAuthority>() {
                    session.require_refused_publication(&self.root_id(), &authority.roots, true)?;
                }
                Err(error)
            }
            ok => ok,
        }
    }

    pub(crate) fn current_status(&self) -> Result<Status> {
        let read = self.metadata_reader()?;
        self.require_index_metadata(&read)?;
        let state = read
            .collection_state()?
            .context("current collection configuration missing")?;
        let analysis = read.analysis(&self.store)?;
        let c = &state.configuration;
        let legacy_adoption = crate::legacy_adoption::current_observation(&self.store, &read)?;
        let discovery_readiness = super::progress::readiness(&read, &self.store)?;
        let rebuild = self.rebuild_metadata()?;
        Ok(Status {
            schema: crate::INDEX_STATUS_SCHEMA,
            retired_vector_inputs: self.retired_vector_inputs()?,
            rebuild: rebuild.observation,
            rebuild_unavailable: rebuild.unavailable,
            legacy_adoption: legacy_adoption.map(|legacy| legacy.observation),
            source_policy: self.source_policy_observation()?,
            source_availability: self.service_source_observation(),
            execution: self.execution_status()?,
            indexing: c.index_coverage(),
            freshness: self.read_freshness(Some(&read), None, None),
            omissions: self.index_omissions(&read, &c.roots),
            left_out_for_size: self.left_out_for_size()?,
            generated_files: self.generated_files_status(&read, c)?,
            retention: crate::maintenance::RetentionObservation {
                policy: None,
                last_maintenance: None,
                error: None,
                receipt_matches_publication: false,
                pending_or_unknown: false,
            },
            publication: Some(envelope(&read)?),
            discovery_readiness,
            source_roots: c
                .roots
                .clone()
                .into_iter()
                .chain([(String::new(), self.root_id())])
                .collect(),
            generation: read.head().sequence,
            collection: self.collection.clone(),
            files: usize::try_from(state.counts.files)?,
            chunks: usize::try_from(state.counts.chunks)?,
            source_bytes: usize::try_from(state.counts.source_bytes)?,
            extractor_version: c.extractor_version.clone(),
            exact_fact_backend: "sqlite",
            lexical_backend: "sqlite-fts5-current",
            semantic_producer: analysis.as_ref().map(|a| a.manifest.producer.clone()),
            imported_facts: analysis.as_ref().map_or(0, |a| a.facts.len()),
            imported_relationships: analysis.as_ref().map_or(0, |a| a.relationships.len()),
        })
    }

    pub(crate) fn current_search(
        &self,
        query: &SearchQuery,
        mode: super::CurrentSearchMode,
    ) -> Result<SearchResponse> {
        self.search_response(query, mode, None)
    }

    /// Search with an optional per-hit snippet allowance applied before the total budget.
    pub fn search_response(
        &self,
        query: &SearchQuery,
        mode: super::CurrentSearchMode,
        snippet_bytes: Option<usize>,
    ) -> Result<SearchResponse> {
        self.search_response_with_filters(
            query,
            mode,
            snippet_bytes,
            &airk_core::result_page::ResultFilters::default(),
        )
    }

    /// Optional selectors apply to authenticated candidates before branch top-k.
    pub fn search_response_with_filters(
        &self,
        query: &SearchQuery,
        mode: super::CurrentSearchMode,
        snippet_bytes: Option<usize>,
        filters: &airk_core::result_page::ResultFilters,
    ) -> Result<SearchResponse> {
        self.search_response_on_read(
            query,
            mode,
            snippet_bytes,
            filters,
            self.current_reader()?,
            SearchPresentation {
                navigation: false,
                node: &airk_core::SearchNodeFilter::default(),
            },
        )
        .map(|response| response.evidence)
    }

    /// Search and automatic definition pointers retain the same sealed reader.
    pub fn search_response_with_navigation(
        &self,
        query: &SearchQuery,
        mode: super::CurrentSearchMode,
        snippet_bytes: Option<usize>,
        filters: &airk_core::result_page::ResultFilters,
    ) -> Result<super::SearchWithDefinitionsResponse> {
        self.search_response_in_node(
            query,
            mode,
            snippet_bytes,
            filters,
            &airk_core::SearchNodeFilter::default(),
        )
    }

    /// Search the selected project/index, optionally narrowed to a root or indexed file.
    pub fn search_response_in_node(
        &self,
        query: &SearchQuery,
        mode: super::CurrentSearchMode,
        snippet_bytes: Option<usize>,
        filters: &airk_core::result_page::ResultFilters,
        node: &airk_core::SearchNodeFilter,
    ) -> Result<super::SearchWithDefinitionsResponse> {
        self.search_response_on_read(
            query,
            mode,
            snippet_bytes,
            filters,
            self.current_reader()?,
            SearchPresentation {
                navigation: true,
                node,
            },
        )
    }

    fn search_response_on_read(
        &self,
        query: &SearchQuery,
        mode: super::CurrentSearchMode,
        snippet_bytes: Option<usize>,
        filters: &airk_core::result_page::ResultFilters,
        read: Arc<CurrentRead>,
        presentation: SearchPresentation<'_>,
    ) -> Result<super::SearchWithDefinitionsResponse> {
        let started = self
            .lexical_nomination_checkpoint
            .as_ref()
            .map(|_| std::time::Instant::now());
        let node = self.search_node_scope(&read, presentation.node)?;
        let disclose_readiness = !read.selected_scope_restricts_paths();
        let evidence = super::search::search_current_read_with_filters(
            &self.store,
            read.clone(),
            None,
            mode,
            query,
            Arc::new(|_| Ok(())),
            super::search::SearchOptions {
                snippet_bytes,
                filters,
                node: node.as_ref(),
            },
        )?;
        let response = SearchResponse {
            execution: Some(evidence.execution),
            publication: Some(RevisionEnvelope::new(
                self.collection.clone(),
                revision(evidence.token),
            )),
            discovery_readiness: disclose_readiness.then_some(evidence.discovery_readiness),
            generation: evidence.token.sequence,
            collection: evidence.collection,
            hits: evidence.hits,
            truncated: evidence.truncated,
        };
        let definitions = if presentation.navigation {
            super::search::definition_hints(&self.store, &read, query, filters, node.as_ref())?
        } else {
            Vec::new()
        };
        if let Some(started) = started.filter(|_| node.is_none()) {
            self.observe_lexical_replay_time(query, filters, &response, started.elapsed());
        }
        if node.is_none() && definitions.is_empty() {
            let _ = self.nominate_lexical_search_miss(&read, query, filters, &response);
        }
        // Navigation and diagnostics run after evidence assembly. Check that
        // the pinned reader is still authorized before returning either result.
        read.token()?;
        Ok(super::SearchWithDefinitionsResponse {
            evidence: response,
            definitions,
        })
    }

    pub(crate) fn current_artifact(
        &self,
        read: &CurrentRead,
        path: &str,
        source_lines: bool,
    ) -> Result<Artifact> {
        let compact = read.artifact(path)?.context("indexed file not found")?;
        let (mut artifact, bytes) = read.load_retained_and_source(&compact)?;
        let retained = compact
            .retained
            .as_ref()
            .context("current retained extraction missing")?;
        if source_lines
            && retained.legacy_origin.is_none()
            && artifact.extraction_method == "utf8"
            && compact
                .retained
                .as_ref()
                .and_then(|r| r.profile.as_ref())
                .is_some_and(|p| p.contract_version == 2)
        {
            artifact.chunks = airk_ingest::chunk(std::str::from_utf8(
                bytes.as_deref().context("source bytes unavailable")?,
            )?);
        }
        Ok(artifact)
    }

    /// The lines of `span` in one indexed file, without their line endings,
    /// whatever passages the index cut them into. Its saved text supplies them
    /// when the index holds that text. The rest of the file is only counted.
    /// `stopped` is asked between the steps and while the lines are counted.
    pub(crate) fn current_code_lines(
        &self,
        read: &CurrentRead,
        path: &str,
        span: RangeInclusive<usize>,
        stopped: &dyn Fn() -> bool,
    ) -> Result<CodeLines> {
        let check = || -> Result<()> {
            ensure!(!stopped(), "the read of the lines ran out of time");
            Ok(())
        };
        let compact = read.artifact(path)?.context("indexed file not found")?;
        check()?;
        let (lines, total) = if read.retained_source_available(&compact) {
            let text = String::from_utf8(read.read_retained_source(&compact)?)?;
            check()?;
            saved_lines(&text, &span, stopped)?
        } else {
            read.verify_retained_source(&compact)?;
            check()?;
            let artifact = read.load_retained(&compact)?;
            check()?;
            joined_lines(&artifact, &span, stopped)?
        };
        Ok(CodeLines {
            language: compact.language,
            content_hash: compact.content_hash,
            lines,
            total,
        })
    }

    /// Authenticate the complete retained inputs, then prepare only selected text.
    /// Sparse physical reads require the separate private-owner component policy.
    pub(crate) fn current_read_lines(
        &self,
        read: &CurrentRead,
        path: &str,
        selection: LineSelection,
        max_bytes: usize,
    ) -> Result<SearchResponse> {
        let compact = read.artifact(path)?.context("indexed file not found")?;
        let retained = compact
            .retained
            .as_ref()
            .context("current retained extraction missing")?;
        if retained.legacy_origin.is_none() && read.private_query_eligible()? {
            let selected = if let Some(lines) =
                read.observe_private_integrity(read.native_line_projection(&self.store, path))?
            {
                let (start, end) = selection.range(lines.lines())?;
                let selected = lines.read_private(start, end, max_bytes)?;
                Some((
                    start,
                    end,
                    airk_core::DocumentLocation::Lines { start, end },
                    selected.text,
                    selected.truncated,
                ))
            } else if let Some(lines) =
                read.observe_private_integrity(read.text_range_projection(&self.store, path))?
            {
                let count = if matches!(
                    selection,
                    LineSelection::Context {
                        maximum_end: true,
                        ..
                    }
                ) {
                    lines.maximum_line_end()
                } else {
                    lines.indexed_lines()
                };
                let (start, end) = selection.range(count)?;
                // Context selection uses the maximum coordinate, but retained
                // snapshot reads still enforce the final chunk end afterward.
                ensure!(
                    end <= lines.indexed_lines(),
                    "line range exceeds indexed source"
                );
                let selected = lines.read_private(start, end, max_bytes)?;
                Some((
                    start,
                    end,
                    selected.location,
                    selected.text,
                    selected.truncated,
                ))
            } else {
                None
            };
            if let Some((start, end, location, text, truncated)) = selected {
                return Ok(SearchResponse {
                    execution: None,
                    publication: Some(envelope(read)?),
                    discovery_readiness: None,
                    generation: read.head().sequence,
                    collection: self.collection.clone(),
                    hits: vec![airk_core::Hit {
                        citation: airk_core::Citation {
                            path: path.into(),
                            content_hash: compact.content_hash,
                            start_line: start,
                            end_line: end,
                            location,
                        },
                        text,
                        truncated,
                    }],
                    truncated,
                });
            }
        }
        let artifact = read.load_retained(&compact)?;
        // Only utf8 files keep their source (Q5); others serve extracted text.
        let bytes = if read.retained_source_available(&compact) {
            Some(read.read_retained_source(&compact)?)
        } else {
            read.verify_retained_source(&compact)?;
            None
        };
        let mut metadata = self.empty_snapshot();
        metadata.generation = read.head().sequence;
        let publication = Some(envelope(read)?);
        if artifact.extraction_method == "utf8"
            && retained.legacy_origin.is_none()
            && compact
                .retained
                .as_ref()
                .and_then(|r| r.profile.as_ref())
                .is_some_and(|p| p.contract_version == 2)
        {
            let source =
                std::str::from_utf8(bytes.as_deref().context("source bytes unavailable")?)?;
            let lines = source.split_inclusive('\n').count();
            let (start, end) = selection.range(lines)?;
            airk_core::validate_budget(1, max_bytes)?;
            ensure!(start > 0 && end >= start, "invalid line range");
            ensure!(end <= lines, "line range exceeds indexed source");
            return Self::selected_lines_response(
                publication,
                &metadata,
                &artifact,
                path,
                start,
                end,
                airk_core::DocumentLocation::Lines { start, end },
                source
                    .split_inclusive('\n')
                    .take(end)
                    .enumerate()
                    .map(|(offset, line)| (offset + 1, line)),
                max_bytes,
            );
        }
        let lines = if matches!(
            selection,
            LineSelection::Context {
                maximum_end: true,
                ..
            }
        ) {
            artifact
                .chunks
                .iter()
                .map(|chunk| chunk.end_line)
                .max()
                .unwrap_or(0)
        } else {
            artifact.chunks.last().map_or(0, |chunk| chunk.end_line)
        };
        let (start, end) = selection.range(lines)?;
        Self::read_snapshot(
            publication,
            &metadata,
            &artifact,
            path,
            start,
            end,
            max_bytes,
        )
    }

    pub(crate) fn current_file_info_with_profile_families(
        &self,
        read: &CurrentRead,
        path: &str,
        include_profile_families: bool,
    ) -> Result<FileInfo> {
        let artifact = read.artifact(path)?.context("indexed file not found")?;
        let retained = artifact
            .retained
            .as_ref()
            .context("current extraction missing")?;
        let legacy = retained.legacy_origin.as_ref();
        let profile = retained.profile.as_ref();
        ensure!(
            legacy.is_some() || profile.is_some(),
            "current extraction profile missing"
        );
        let state = read
            .collection_state()?
            .context("current configuration missing")?;
        let scalars = if read.private_query_eligible()? {
            read.observe_private_integrity(read.file_scalars(path))?
        } else {
            None
        };
        let indexed_lines = match scalars {
            Some(scalars) => scalars.indexed_lines,
            None => {
                read.file_metadata(&self.store, path)?
                    .context("current file metadata missing")?
                    .indexed_lines
            }
        };
        let profile_families = if include_profile_families && legacy.is_none() {
            Some(self.current_profile_families(
                read,
                path,
                &artifact.content_hash,
                profile.context("current extraction profile missing")?,
                &state.configuration,
            )?)
        } else {
            None
        };
        Ok(FileInfo {
            schema: "airk.index.file-info/2",
            legacy_saved_evidence: legacy.cloned().map(|origin| {
                crate::legacy_adoption::LegacySavedFileCompatibility {
                    origin,
                    profile_families_available: false,
                }
            }),
            profile_families,
            publication: Some(envelope(read)?),
            source: airk_store::roots::source_location(
                &self.root_id(),
                &state.configuration.roots,
                path,
            )?,
            generation: read.head().sequence,
            collection: self.collection.clone(),
            path: path.into(),
            content_hash: artifact.content_hash,
            source_bytes: artifact.bytes,
            language: artifact.language.clone(),
            extraction_method: artifact.extraction_method.clone(),
            parse_status: artifact.parse_status,
            chunks: retained.chunks,
            facts: retained.facts,
            indexed_lines,
            line_basis: if legacy.is_some() {
                "saved-extracted-text; cite original location"
            } else if artifact.extraction_method == "utf8" {
                "source"
            } else {
                "extracted-text; cite original location"
            },
        })
    }

    pub(crate) fn current_facts(
        &self,
        read: &CurrentRead,
        query: &airk_core::FactQuery,
        code_only: bool,
        options: &airk_core::discovery::DiscoveryOptions,
    ) -> Result<FactsResponse> {
        self.current_facts_with_options(
            read,
            query,
            code_only,
            options,
            &airk_core::discovery::FactDiscoveryOptions::default(),
        )
    }

    pub(crate) fn current_facts_with_options(
        &self,
        read: &CurrentRead,
        query: &airk_core::FactQuery,
        code_only: bool,
        options: &airk_core::discovery::DiscoveryOptions,
        fact_options: &airk_core::discovery::FactDiscoveryOptions,
    ) -> Result<FactsResponse> {
        let page = read.native_facts_page_with_options(
            &self.store,
            query,
            code_only,
            options,
            fact_options,
        )?;
        let state = read
            .collection_state()?
            .context("current configuration missing")?;
        Ok(FactsResponse {
            minimal: page.minimal,
            page: page.page,
            outline: page.outline,
            indexing: state.configuration.index_coverage(),
            publication: Some(envelope(read)?),
            generation: read.head().sequence,
            collection: page.collection,
            facts: page.facts,
            truncated: page.truncated,
        })
    }
}

#[cfg(test)]
mod range_preparation_tests;

#[cfg(test)]
mod projected_consumer_tests;

#[cfg(test)]
mod joined_lines_tests;

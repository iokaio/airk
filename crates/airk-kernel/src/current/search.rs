// SPDX-License-Identifier: Apache-2.0
//! One request gate for lexical selection and retained citations.
use super::{MAX_LEXICAL_VALIDATION_BYTES, open_selected_lexical};
use airk_core::scoped_reads::CompiledReadScope;
use airk_core::search_execution::{RequestedMode, SearchExecution};
use airk_core::{Hit, SearchQuery, SearchResponse, result_page::ResultFilters};
use airk_retrieval::{bounded::Charge, terms, truncate_utf8};
use airk_store::{
    FileStore,
    current::lexical::{CurrentLexicalCandidate, stable_id},
    current::{CurrentRead, CurrentScope, CurrentToken, postings::Lookup},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::BTreeSet, sync::Arc};

#[cfg(test)]
mod v2_tests;

const MAX_SCOPED_PATHS: usize = 4096;
const MAX_FILTER_PATH_BYTES: usize = 4 << 20;
const MAX_HINT_FILES: usize = 4;
const MAX_HINT_READ_BYTES: usize = 1 << 20;
const MAX_HINT_OUTPUT_BYTES: usize = 4096;

#[derive(Serialize)]
pub struct SearchWithDefinitionsResponse {
    #[serde(flatten)]
    pub evidence: SearchResponse,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub definitions: Vec<DefinitionHint>,
}

#[derive(Serialize)]
pub struct DefinitionHint {
    pub name: String,
    pub total_matches: Option<usize>,
    pub lower_bound: usize,
    pub complete: bool,
    pub evidence_scope: &'static str,
    pub suggested_tool: &'static str,
    pub matches: Vec<DefinitionPointer>,
}

#[derive(Serialize)]
pub struct DefinitionPointer {
    pub citation: airk_core::Citation,
    pub symbol_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CurrentSearchMode {
    Default,
    Lexical,
}

impl From<CurrentSearchMode> for RequestedMode {
    fn from(mode: CurrentSearchMode) -> Self {
        match mode {
            CurrentSearchMode::Default => Self::Default,
            CurrentSearchMode::Lexical => Self::Lexical,
        }
    }
}

#[derive(Serialize)]
pub struct CurrentSearchEvidence {
    pub token: CurrentToken,
    pub collection: String,
    pub mode: CurrentSearchMode,
    pub execution: SearchExecution,
    pub discovery_readiness: airk_core::readiness::DiscoveryReadiness,
    pub hits: Vec<Hit>,
    pub truncated: bool,
}

pub(crate) struct SearchOptions<'a> {
    pub snippet_bytes: Option<usize>,
    pub filters: &'a ResultFilters,
    pub node: Option<&'a CompiledReadScope>,
}

/// Validate the exact publication and materialize its lexical evidence under one
/// reader. An expired token fails before any candidates are selected.
pub fn search_current(
    store: &FileStore,
    scope: &CurrentScope,
    expected: Option<&CurrentToken>,
    mode: CurrentSearchMode,
    query: &SearchQuery,
    charge: Charge,
) -> Result<CurrentSearchEvidence> {
    search_current_with_snippets(store, scope, expected, mode, query, charge, None)
}

pub(crate) fn search_current_with_snippets(
    store: &FileStore,
    scope: &CurrentScope,
    expected: Option<&CurrentToken>,
    mode: CurrentSearchMode,
    query: &SearchQuery,
    _charge: Charge,
    snippet_bytes: Option<usize>,
) -> Result<CurrentSearchEvidence> {
    search_current_read_with_snippets(
        store,
        store.current_read(scope)?,
        expected,
        mode,
        query,
        _charge,
        snippet_bytes,
    )
}

/// Kernel callers provide the exact sealed request reader; ordinary adapters
/// above keep strict store reads and cannot manufacture native authority.
pub(crate) fn search_current_read_with_snippets(
    store: &FileStore,
    read: Arc<CurrentRead>,
    expected: Option<&CurrentToken>,
    mode: CurrentSearchMode,
    query: &SearchQuery,
    _charge: Charge,
    snippet_bytes: Option<usize>,
) -> Result<CurrentSearchEvidence> {
    search_current_read_with_filters(
        store,
        read,
        expected,
        mode,
        query,
        _charge,
        SearchOptions {
            snippet_bytes,
            filters: &ResultFilters::default(),
            node: None,
        },
    )
}

pub(crate) fn search_current_read_with_filters(
    store: &FileStore,
    read: Arc<CurrentRead>,
    expected: Option<&CurrentToken>,
    mode: CurrentSearchMode,
    query: &SearchQuery,
    _charge: Charge,
    options: SearchOptions<'_>,
) -> Result<CurrentSearchEvidence> {
    let SearchOptions {
        snippet_bytes,
        filters,
        node,
    } = options;
    query.validate()?;
    if let Some(expected) = expected {
        read.require_token(expected)?;
    }
    let scoped_paths = if filters.is_empty() && node.is_none() {
        None
    } else {
        filtered_paths(&read, query, filters, node)?
    };
    let discovery_readiness = super::progress::readiness(&read, store)?;
    let lexical = open_selected_lexical(store, &read)?;
    let candidates =
        lexical.search_paths(query, scoped_paths.as_ref().map(|scope| &scope.paths))?;
    ensure!(
        candidates.manifest_digest == read.head().lexical_commit,
        "current lexical candidate manifest mismatch"
    );

    let mut truncated = candidates.incomplete
        || scoped_paths.as_ref().is_some_and(|scope| scope.incomplete)
        || discovery_readiness.state != airk_core::readiness::DiscoveryState::Ready;
    let mut seen = BTreeSet::new();
    let mut hits = Vec::new();
    let mut remaining = query.max_bytes;
    let mut read_bytes = 0;
    let wanted = terms(&query.text);
    for candidate in candidates.values {
        if !seen.insert(candidate.stable_id) {
            continue;
        }
        if hits.len() == query.limit || remaining == 0 {
            truncated = true;
            break;
        }
        let mut hit = materialize(store, &read, query, candidate, &wanted, &mut read_bytes)?;
        if let Some(snippet_bytes) = snippet_bytes {
            focus_hit(&mut hit, &query.text, snippet_bytes.min(remaining));
        }
        let (text, cut) = truncate_utf8(&hit.text, remaining);
        remaining -= text.len();
        hit.text = text;
        hit.truncated |= cut;
        truncated |= hit.truncated;
        hits.push(hit);
    }
    Ok(CurrentSearchEvidence {
        token: read.token()?,
        collection: read.head().scope.collection.clone(),
        mode: CurrentSearchMode::Lexical,
        execution: SearchExecution::lexical(mode.into()),
        discovery_readiness,
        hits,
        truncated,
    })
}

struct ScopedPaths {
    paths: BTreeSet<String>,
    incomplete: bool,
}

/// One language has its own postings. Several share the whole file roster.
pub(crate) fn language_lookup(filters: &ResultFilters) -> Lookup<'_> {
    match filters.languages.as_slice() {
        [language] => Lookup::Language(language),
        _ => Lookup::Files,
    }
}

/// Classify saved metadata before either branch takes its bounded top-k. Limits
/// describe visited roster work, not a promise that the filtered corpus is small.
fn filtered_paths(
    read: &CurrentRead,
    query: &SearchQuery,
    filters: &ResultFilters,
    node: Option<&CompiledReadScope>,
) -> Result<Option<ScopedPaths>> {
    // A permanent source-policy deny is enforced by its removal publication
    // (reads are admitted only once it is applied) and by the per-pointer and
    // per-artifact path checks of every branch. Only a selected scope that
    // omits sources of this publication needs a bounded roster; a policy alone
    // must not reduce every search to the first roster page of paths.
    if filters.is_empty() && node.is_none() && !read.selected_scope_restricts_paths() {
        return Ok(None);
    }
    let lookup = language_lookup(filters);
    let roster = node_paths(read, lookup, query, node, MAX_SCOPED_PATHS)?;
    let mut scope = ScopedPaths {
        paths: BTreeSet::new(),
        incomplete: roster.next_after.is_some(),
    };
    let mut bytes = 2usize;
    for path in roster.paths {
        let artifact = read
            .artifact(&path)?
            .context("filtered search artifact missing")?;
        if !filters.matches(&artifact) {
            continue;
        }
        let encoded = serde_json::to_string(&path)?.len() + 1;
        if bytes.saturating_add(encoded) > MAX_FILTER_PATH_BYTES {
            scope.incomplete = true;
            break;
        }
        bytes += encoded;
        scope.paths.insert(path);
    }
    Ok(Some(scope))
}

/// The postings owner intersects with reader authority first, then applies
/// the immutable node predicate before its page limit and branch ranking.
fn node_paths(
    read: &CurrentRead,
    lookup: Lookup<'_>,
    query: &SearchQuery,
    node: Option<&CompiledReadScope>,
    limit: usize,
) -> Result<airk_store::current::postings::PathPage> {
    let prefix = query.path_prefix.as_deref().unwrap_or("");
    let Some(node) = node else {
        return read.lookup_paths(lookup, prefix, None, limit);
    };
    let atom = node.atoms.first().context("missing search node")?;
    let prefix = if atom.path.starts_with(prefix) {
        &atom.path
    } else {
        prefix
    };
    read.lookup_paths_filtered(lookup, prefix, None, limit, |path| {
        Ok(node.allows_path(path))
    })
}

fn identifier_tokens(text: &str) -> Vec<&str> {
    let words = text
        .split(|character: char| !character.is_alphanumeric() && character != '_')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    let mut identifiers = BTreeSet::new();
    for word in &words {
        if word.len() > 128 || word.chars().next().is_none_or(|first| first.is_numeric()) {
            continue;
        }
        if words.len() == 1 || word.contains('_') || word.chars().any(char::is_uppercase) {
            identifiers.insert(*word);
        }
    }
    if identifiers.len() > 4 {
        Vec::new()
    } else {
        identifiers.into_iter().collect()
    }
}

/// Navigation is supplemental native evidence, not a rewrite or a reranker.
/// Reads, file visits and serialized pointers have independent small ceilings.
pub(crate) fn definition_hints(
    _store: &FileStore,
    read: &CurrentRead,
    query: &SearchQuery,
    filters: &ResultFilters,
    node: Option<&CompiledReadScope>,
) -> Result<Vec<DefinitionHint>> {
    let mut hints = Vec::new();
    let mut files = 0usize;
    let mut work = 0usize;
    let mut output = 2usize;
    for name in identifier_tokens(&query.text) {
        let roster = node_paths(read, Lookup::FactName(name), query, node, MAX_HINT_FILES)?;
        let mut complete = roster.next_after.is_none();
        let mut matches = Vec::new();
        let mut count = 0usize;
        for path in roster.paths {
            let artifact = read
                .artifact(&path)?
                .context("definition hint artifact missing")?;
            if !filters.matches(&artifact) {
                continue;
            }
            let retained = artifact
                .retained
                .as_ref()
                .context("definition hint extraction missing")?;
            let bytes = artifact
                .bytes
                .saturating_add(retained.object_bytes)
                .saturating_add(read.file_metadata_bytes(&path)?);
            if files == MAX_HINT_FILES || bytes > MAX_HINT_READ_BYTES.saturating_sub(work) {
                complete = false;
                break;
            }
            files += 1;
            work += bytes;
            // Supplemental navigation reads only this bounded native extraction,
            // not a global imported-analysis merge whose work is outside this
            // helper's small allowance. Source verification remains mandatory.
            let native = read.observe_private_integrity((|| -> Result<_> {
                let native = read.load_retained_bounded(&artifact, retained.object_bytes as u64)?;
                // Checks the record's source hash only; no source is read (Q5).
                read.verify_retained_source(&artifact)?;
                Ok(native)
            })())?;
            for fact in native.facts {
                let Some(code) = fact.code else { continue };
                if fact.kind != "definition"
                    || code.basis == airk_core::EvidenceBasis::Imported
                    || (fact.name != name && code.qualified_name != name && code.symbol_id != name)
                {
                    continue;
                }
                count += 1;
                if matches.len() < 4 {
                    matches.push(DefinitionPointer {
                        citation: airk_core::Citation {
                            path: artifact.path.clone(),
                            content_hash: artifact.content_hash.clone(),
                            start_line: fact.start_line,
                            end_line: fact.end_line,
                            location: fact.location,
                        },
                        symbol_id: Some(code.symbol_id),
                    });
                }
            }
        }
        if count == 0 {
            continue;
        }
        let mut hint = DefinitionHint {
            name: name.into(),
            total_matches: complete.then_some(count),
            lower_bound: count,
            complete,
            evidence_scope: "native_definition_records",
            suggested_tool: "symbols",
            matches,
        };
        // Dropping supplemental pointers does not falsify the verified count;
        // counts describe the named native record scope, not returned pointers.
        while !hint.matches.is_empty()
            && output.saturating_add(serde_json::to_vec(&hint)?.len() + 1) > MAX_HINT_OUTPUT_BYTES
        {
            hint.matches.pop();
        }
        let bytes = serde_json::to_vec(&hint)?.len() + 1;
        if output.saturating_add(bytes) > MAX_HINT_OUTPUT_BYTES {
            break;
        }
        output += bytes;
        hints.push(hint);
    }
    Ok(hints)
}

/// Exact dot products over the pinned plain vector generation.
fn materialize(
    store: &FileStore,
    read: &CurrentRead,
    query: &SearchQuery,
    candidate: CurrentLexicalCandidate,
    wanted: &BTreeSet<String>,
    read_bytes: &mut u64,
) -> Result<Hit> {
    let path = candidate.citation.path.as_str();
    ensure!(
        query
            .path_prefix
            .as_ref()
            .is_none_or(|prefix| path.starts_with(prefix)),
        "current candidate outside requested scope"
    );
    let compact = read
        .artifact(path)?
        .context("current search artifact missing")?;
    let retained = compact
        .retained
        .as_ref()
        .context("current search retained object missing")?;
    let cost = u64::try_from(compact.bytes)?
        .checked_add(u64::try_from(retained.object_bytes)?)
        .context("current search read cost overflow")?;
    let charged = read_bytes
        .checked_add(cost)
        .context("current search read budget overflow")?;
    ensure!(
        charged <= MAX_LEXICAL_VALIDATION_BYTES,
        "current search evidence read budget exceeded"
    );
    *read_bytes = charged;
    lexical_hit(store, read, &compact, candidate, |found| {
        !wanted.is_empty() && wanted.is_subset(found)
    })
}

/// One lexical chunk, verified against its retained extraction; `matches`
/// confirms the chunk's own terms satisfy the query that selected it.
fn lexical_hit(
    store: &FileStore,
    read: &CurrentRead,
    compact: &airk_core::Artifact,
    candidate: CurrentLexicalCandidate,
    matches: impl FnOnce(&BTreeSet<String>) -> bool,
) -> Result<Hit> {
    let path = &candidate.citation.path;
    ensure!(
        candidate.stable_id == stable_id(&compact.path, candidate.local)?,
        "current lexical document identity mismatch"
    );
    let private = read.private_query_eligible()?;
    let text = if private {
        read.observe_private_integrity(read.text_range_projection(store, path))?
    } else {
        None
    };
    let chunk = if let Some(text) = text {
        read.observe_private_integrity(text.chunk_private(usize::try_from(candidate.local)?))?
    } else {
        let result = (|| -> Result<_> {
            let full = super::load_lexical_artifact(read, compact)?;
            Ok(full
                .chunks
                .get(usize::try_from(candidate.local)?)
                .context("current lexical local chunk missing")?
                .clone())
        })();
        if private {
            read.observe_private_integrity(result)?
        } else {
            result?
        }
    };
    read.observe_private_integrity((|| -> Result<()> {
        ensure!(
            compact.content_hash == candidate.citation.content_hash
                && chunk.start_line == candidate.citation.start_line
                && chunk.end_line == candidate.citation.end_line
                && chunk.location == candidate.citation.location,
            airk_store::current::PrivateIntegrityFailure
        );
        Ok(())
    })())?;
    read.observe_private_integrity((|| -> Result<()> {
        ensure!(
            matches(&terms(&format!("{} {}", compact.path, chunk.text))),
            airk_store::current::PrivateIntegrityFailure
        );
        Ok(())
    })())?;
    Ok(Hit {
        citation: candidate.citation,
        text: chunk.text.clone(),
        truncated: false,
    })
}

/// Focus before response budget accounting, preserving original document locations.
pub(crate) fn focus_hit(hit: &mut Hit, query: &str, allowance: usize) {
    if hit.text.len() <= allowance {
        return;
    }
    let span = airk_retrieval::focus_span(&hit.text, query, allowance);
    apply_snippet(hit, span);
}

fn apply_snippet(hit: &mut Hit, span: airk_core::location::ByteSpan) {
    let first = hit.citation.start_line
        + hit.text[..span.start]
            .bytes()
            .filter(|b| *b == b'\n')
            .count();
    let last = first
        + hit.text.as_bytes()[span.start..span.end.saturating_sub(1).max(span.start)]
            .iter()
            .filter(|b| **b == b'\n')
            .count();
    hit.citation.start_line = first;
    hit.citation.end_line = last;
    if matches!(
        hit.citation.location,
        airk_core::DocumentLocation::Lines { .. }
    ) {
        hit.citation.location = airk_core::DocumentLocation::Lines {
            start: first,
            end: last,
        };
    }
    hit.text = hit.text[span.start..span.end].to_owned();
    hit.truncated = true;
}

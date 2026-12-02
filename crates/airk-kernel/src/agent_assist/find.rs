// SPDX-License-Identifier: Apache-2.0
//! `find_code` (`airk.agent.find/1`, `airk-core/src/agent_assist/CONTRACT.md`
//! decision A9): where something is, definitions first, then uses, then
//! text. Each location carries the range of its enclosing definition and the
//! file's role; a definition carries how many places use it and the tests that
//! cover it. Built from index structure; no passage text is returned.
use super::live::LiveFiles;
use super::*;
use airk_core::{
    Artifact, Fact,
    agent_assist::{
        TestsTarget,
        tools::{
            AgentToolError, FIND_SCHEMA, FindKind, FindReply, FindRequest, FindResult,
            LimitReached, LineRange, MAX_QUERY_BYTES, Outcome, query_name,
        },
    },
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

// Bounds are settings (decision A14; `airk-core/src/agent_assist/settings.rs`).
use airk_core::agent_assist::settings::usize_of;

/// Files read for the definitions of one name.
pub(super) fn max_definition_files() -> usize {
    usize_of(assist().find_definition_files)
}
/// Lexical chunks examined for the uses of one name.
fn use_chunks() -> usize {
    usize_of(assist().find_use_chunks)
}
/// Reply size with detail, for both tools.
pub(super) fn detail_bytes() -> usize {
    usize_of(assist().detail_bytes)
}

/// Artifacts loaded once a request.
#[derive(Default)]
pub(super) struct Artifacts {
    loaded: HashMap<String, Artifact>,
}

impl Artifacts {
    pub(super) fn get(
        &mut self,
        kernel: &Kernel,
        read: &CurrentRead,
        path: &str,
    ) -> Result<&Artifact> {
        if !self.loaded.contains_key(path) {
            let artifact = kernel.current_artifact(read, path, false)?;
            self.loaded.insert(path.to_owned(), artifact);
        }
        Ok(&self.loaded[path])
    }
}

/// The innermost indexed definition whose range holds `line`.
pub(super) fn enclosing(artifact: &Artifact, line: usize) -> Option<&Fact> {
    artifact
        .facts
        .iter()
        .filter(|fact| {
            fact.kind == "definition" && fact.start_line <= line && line <= fact.end_line
        })
        .min_by_key(|fact| (fact.end_line - fact.start_line, fact.start_line))
}

/// The indexed text of one line, when a chunk holds it.
pub(super) fn line_text(artifact: &Artifact, line: usize) -> Option<&str> {
    artifact
        .chunks
        .iter()
        .find(|chunk| chunk.start_line <= line && line <= chunk.end_line)
        .and_then(|chunk| chunk.text.lines().nth(line - chunk.start_line))
}

pub(super) fn range_of(fact: &Fact) -> LineRange {
    LineRange {
        start: fact.start_line,
        end: fact.end_line.max(fact.start_line),
    }
}

pub(super) fn revision(read: &CurrentRead) -> Result<String> {
    Ok(crate::current::runtime::envelope(read)?.token.to_string())
}

/// The reader of the current publication, or the typed "unavailable" error.
pub(super) fn reader(kernel: &Kernel) -> Result<std::sync::Arc<CurrentRead>> {
    kernel
        .current_reader()
        .map_err(|error| AgentToolError::unavailable(format!("{error:#}")))
}

/// A collection-relative path prefix: no absolute path, backslash, `..` or NUL.
pub(super) fn valid_relative(path: &str) -> bool {
    path.len() <= 4096
        && !path.starts_with('/')
        && !path.contains(['\\', ':', '\0'])
        && !path.split('/').any(|part| part == "..")
}

/// Paths a posting names under `prefix`, at most `cap`.
pub(super) fn paths_under(
    read: &CurrentRead,
    lookup: Lookup<'_>,
    prefix: &str,
    cap: usize,
) -> Result<(Vec<String>, bool)> {
    let mut paths = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = read.lookup_paths(lookup, prefix, after.as_deref(), 512)?;
        paths.extend(page.paths);
        if paths.len() >= cap {
            paths.truncate(cap);
            return Ok((paths, page.next_after.is_some()));
        }
        match page.next_after {
            Some(next) => after = Some(next),
            None => return Ok((paths, false)),
        }
    }
}

/// Where the lexical index finds `name` written, as (path, line), outside its own definitions.
pub(super) fn use_sites(
    kernel: &Kernel,
    read: &CurrentRead,
    artifacts: &mut Artifacts,
    name: &str,
    prefix: Option<&str>,
    deadline: Instant,
) -> Result<(Vec<(String, usize)>, bool)> {
    let query = SearchQuery {
        text: name.to_owned(),
        path_prefix: prefix.map(str::to_owned),
        limit: use_chunks(),
        max_bytes: 65_536,
    };
    let page = read.lexical_reference_page(&query, None, false, true, None)?;
    let mut cut = page.values.len() >= use_chunks() || page.incomplete;
    let mut sites = BTreeSet::new();
    for candidate in page.values {
        if Instant::now() >= deadline {
            cut = true;
            break;
        }
        let citation = candidate.citation;
        let artifact = artifacts.get(kernel, read, &citation.path)?;
        for chunk in &artifact.chunks {
            if chunk.end_line < citation.start_line || chunk.start_line > citation.end_line {
                continue;
            }
            for (offset, text) in chunk.text.lines().enumerate() {
                let line = chunk.start_line + offset;
                if !(citation.start_line..=citation.end_line).contains(&line)
                    || !identifiers(text).any(|word| word == name)
                {
                    continue;
                }
                let own = artifact.facts.iter().any(|fact| {
                    fact.kind == "definition" && fact.name == name && fact.start_line == line
                });
                if !own {
                    sites.insert((citation.path.clone(), line));
                }
            }
        }
    }
    Ok((sites.into_iter().collect(), cut))
}

struct Found {
    result: FindResult,
    first_line: Option<String>,
}

impl Kernel {
    /// `find_code` within its time limit (decision A11).
    pub fn find_code(&self, request: &FindRequest) -> Result<FindReply> {
        self.find_code_until(
            request,
            Instant::now() + Duration::from_millis(assist().find_time_limit_ms),
        )
    }

    /// `find_code` with an explicit deadline, for the time-limit tests.
    pub fn find_code_until(&self, request: &FindRequest, deadline: Instant) -> Result<FindReply> {
        self.find_code_captured(request, deadline, &mut None)
    }

    pub(super) fn find_code_captured(
        &self,
        request: &FindRequest,
        deadline: Instant,
        capture: &mut Option<super::combined::Capture>,
    ) -> Result<FindReply> {
        let query = request.query.trim();
        if query.is_empty() || query.len() > MAX_QUERY_BYTES || query.contains('\0') {
            return Err(AgentToolError::invalid(format!(
                "query must be 1..{MAX_QUERY_BYTES} bytes without NUL"
            )));
        }
        let settings = assist();
        let max_limit = usize_of(settings.find_max_limit);
        let limit = request
            .limit
            .unwrap_or(usize_of(settings.find_default_limit));
        if !(1..=max_limit).contains(&limit) {
            return Err(AgentToolError::invalid(format!(
                "limit must be 1..{max_limit}"
            )));
        }
        let prefix = request.path.as_deref().filter(|p| !p.is_empty());
        if prefix.is_some_and(|p| !valid_relative(p)) {
            return Err(AgentToolError::invalid(
                "path must be a collection-relative indexed path prefix",
            ));
        }
        let read = reader(self)?;
        let mut reply = FindReply {
            schema: FIND_SCHEMA.into(),
            query: query.to_owned(),
            kind: request.kind,
            revision: revision(&read)?,
            outcome: Outcome::NothingFound,
            results: Vec::new(),
            total: 0,
            dropped: 0,
            changed: Vec::new(),
            limit_reached: None,
            settings: stamp(),
        };
        if let Some(prefix) = prefix
            && read
                .lookup_paths(Lookup::Files, prefix, None, 1)?
                .paths
                .is_empty()
        {
            reply.outcome = Outcome::NotIndexed;
            return Ok(reply);
        }
        let mut artifacts = Artifacts::default();
        let name = query_name(query);
        let wants = |kind: FindKind| request.kind.is_none_or(|k| k == kind);
        let mut found: Vec<Found> = Vec::new();
        let mut cut = false;

        if let Some(name) = name {
            // Definitions of the name (or of the exact qualified name asked for).
            let mut definitions = Vec::new();
            if wants(FindKind::Definition) {
                let (paths, more) = paths_under(
                    &read,
                    Lookup::FactName(name),
                    prefix.unwrap_or(""),
                    max_definition_files(),
                )?;
                cut |= more;
                for path in paths {
                    if Instant::now() >= deadline {
                        cut = true;
                        break;
                    }
                    let artifact = artifacts.get(self, &read, &path)?;
                    let role = test_catalog::role(&path, &artifact.language);
                    for fact in artifact.facts.iter().filter(|fact| {
                        fact.kind == "definition"
                            && (fact.name == name
                                || fact
                                    .code
                                    .as_ref()
                                    .is_some_and(|c| c.qualified_name == query))
                    }) {
                        definitions.push(Found {
                            first_line: line_text(artifact, fact.start_line).map(str::to_owned),
                            result: FindResult {
                                path: path.clone(),
                                line: fact.start_line,
                                kind: FindKind::Definition,
                                role,
                                name: Some(fact.name.clone()),
                                range: Some(range_of(fact)),
                                live: airk_core::agent_assist::tools::Live::Current,
                                uses: None,
                                first_uses: Vec::new(),
                                tests: Vec::new(),
                                syntax_kind: request.detail.then(|| fact.syntax_kind.clone()),
                                signature: request
                                    .detail
                                    .then(|| fact.code.as_ref().and_then(|c| c.signature.clone()))
                                    .flatten(),
                            },
                        });
                    }
                }
                // Source before tests and documents, then by path and line.
                definitions.sort_by(|a, b| {
                    (a.result.role, &a.result.path, a.result.line).cmp(&(
                        b.result.role,
                        &b.result.path,
                        b.result.line,
                    ))
                });
            }
            let need_uses = wants(FindKind::Uses) || !definitions.is_empty();
            let (sites, more) = if need_uses && Instant::now() < deadline {
                use_sites(self, &read, &mut artifacts, name, prefix, deadline)?
            } else {
                (Vec::new(), false)
            };
            cut |= more;
            for (index, definition) in definitions.iter_mut().enumerate() {
                definition.result.uses = Some(sites.len());
                definition.result.first_uses = sites
                    .iter()
                    .filter(|(path, _)| *path != definition.result.path)
                    .chain(
                        sites
                            .iter()
                            .filter(|(path, _)| *path == definition.result.path),
                    )
                    .take(usize_of(settings.find_first_uses))
                    .map(|(path, line)| format!("{path}:{line}"))
                    .collect();
                if index < usize_of(settings.find_tested_definitions)
                    && definition.result.role == airk_core::agent_assist::FileRole::Source
                    && Instant::now() < deadline
                    && let Ok(tests) = self.covering_tests(&TestsTarget {
                        path: definition.result.path.clone(),
                        symbol: definition.result.name.clone(),
                    })
                {
                    definition.result.tests = tests
                        .links
                        .into_iter()
                        .take(3)
                        .map(|link| link.path)
                        .collect();
                }
            }
            found.extend(definitions);
            if wants(FindKind::Uses) {
                for (path, line) in sites {
                    let artifact = artifacts.get(self, &read, &path)?;
                    let outer = enclosing(artifact, line);
                    found.push(Found {
                        first_line: outer
                            .and_then(|f| line_text(artifact, f.start_line))
                            .map(str::to_owned),
                        result: FindResult {
                            role: test_catalog::role(&path, &artifact.language),
                            name: outer.map(|f| f.name.clone()),
                            range: outer.map(range_of),
                            path,
                            line,
                            kind: FindKind::Uses,
                            live: airk_core::agent_assist::tools::Live::Current,
                            uses: None,
                            first_uses: Vec::new(),
                            tests: Vec::new(),
                            syntax_kind: None,
                            signature: None,
                        },
                    });
                }
            }
        }
        // Text: a phrase, or what a name's definitions and uses did not cover.
        if (name.is_none() && request.kind.is_none_or(|k| k == FindKind::Text))
            || request.kind == Some(FindKind::Text)
            || (request.kind.is_none() && found.len() < limit && settings.find_text_fallback)
        {
            if Instant::now() < deadline {
                let text_hits = usize_of(settings.find_text_hits);
                let query_text = SearchQuery {
                    text: query.to_owned(),
                    path_prefix: prefix.map(str::to_owned),
                    limit: text_hits,
                    max_bytes: 65_536,
                };
                let response = self.search(&query_text)?;
                cut |= response.truncated && response.hits.len() >= text_hits;
                let mut hits = response.hits;
                // `find.vectorFallback`: vector matches after the lexical ones, when vectors exist.
                if settings.find_vector_fallback
                    && Instant::now() < deadline
                    && let Ok(vector) = self.semantic_search(&query_text)
                {
                    hits.extend(vector.hits);
                }
                let before_text = found.len();
                for hit in hits {
                    let path = hit.citation.path;
                    let line = hit.citation.start_line;
                    let artifact = artifacts.get(self, &read, &path)?;
                    let outer = enclosing(artifact, line);
                    let duplicate = found.iter().any(|f| {
                        f.result.path == path
                            && (f.result.line == line
                                || (outer.is_some() && f.result.range == outer.map(range_of)))
                    });
                    if duplicate {
                        continue;
                    }
                    found.push(Found {
                        first_line: outer
                            .and_then(|f| line_text(artifact, f.start_line))
                            .map(str::to_owned),
                        result: FindResult {
                            role: test_catalog::role(&path, &artifact.language),
                            name: outer.map(|f| f.name.clone()),
                            range: outer.map(range_of),
                            path,
                            line,
                            kind: FindKind::Text,
                            live: airk_core::agent_assist::tools::Live::Current,
                            uses: None,
                            first_uses: Vec::new(),
                            tests: Vec::new(),
                            syntax_kind: None,
                            signature: None,
                        },
                    });
                }
                // Role weights (only when changed from the defaults), then the local model
                // (`model.find`), reorder the text matches; definitions and uses keep their places.
                let text = &mut found[before_text..];
                if settings.weights_changed() {
                    text.sort_by(|a, b| {
                        settings
                            .role_weight(b.result.role)
                            .total_cmp(&settings.role_weight(a.result.role))
                    });
                }
                if settings.model_find
                    && let Some(rank) = self.model_rank(query, text.len(), deadline)
                {
                    text.sort_by_key(|f| {
                        rank.get(f.result.path.as_str())
                            .copied()
                            .unwrap_or(usize::MAX)
                    });
                }
            } else {
                cut = true;
            }
        }

        reply.total = found.len();
        let allocation = capture.as_ref().map(|capture| capture.allocation);
        let mut live = LiveFiles::new(deadline, allocation);
        for mut entry in found {
            if reply.results.len() == limit {
                break;
            }
            if Instant::now() >= deadline {
                reply.limit_reached = Some(LimitReached::Time);
                break;
            }
            let range = entry.result.range.unwrap_or(LineRange {
                start: entry.result.line,
                end: entry.result.line,
            });
            if !settings.live_check_at(reply.results.len()) {
                entry.result.live = airk_core::agent_assist::tools::Live::Unchecked;
                if let Some(capture) = capture {
                    capture.ranges.push(range);
                }
                reply.results.push(entry.result);
                continue;
            }
            let Some((moved, state)) = live.confirm(
                &read,
                &entry.result.path,
                range,
                entry.first_line.as_deref(),
                entry.result.name.as_deref().or(name),
            ) else {
                reply.dropped += 1;
                continue;
            };
            let shift = moved.start as isize - range.start as isize;
            entry.result.line = (entry.result.line as isize + shift).max(1) as usize;
            if entry.result.range.is_some() {
                entry.result.range = Some(moved);
            }
            entry.result.live = state;
            if let Some(capture) = capture {
                capture.ranges.push(range);
            }
            reply.results.push(entry.result);
        }
        if Instant::now() >= deadline && reply.limit_reached.is_none() && cut {
            reply.limit_reached = Some(LimitReached::Time);
        }
        // A list cut for size or an incomplete index page before the deadline is still partial;
        // disclose it so a caller that needs every use can refuse it (Bearing N5, decision A37).
        if cut && reply.limit_reached.is_none() {
            reply.limit_reached = Some(LimitReached::Size);
        }
        reply.changed = live.changed();
        reply.outcome = if reply.results.is_empty() {
            Outcome::NothingFound
        } else {
            Outcome::Found
        };
        let cap = if request.detail {
            detail_bytes()
        } else {
            usize_of(settings.find_concise_bytes)
        };
        let cap = allocation.map_or(cap, |allocation| cap.min(allocation.max_bytes));
        while serde_json::to_vec(&reply)?.len() > cap && !reply.results.is_empty() {
            reply.results.pop();
            reply.limit_reached = Some(LimitReached::Size);
        }
        if let Some(capture) = capture {
            capture.ranges.truncate(reply.results.len());
            capture.source_check_limited = live.limited();
        }
        Ok(reply)
    }
}

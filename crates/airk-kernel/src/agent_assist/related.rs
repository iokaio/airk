// SPDX-License-Identifier: Apache-2.0
//! `related_code` (`airk.agent.related/1`, `airk-core/src/agent_assist/CONTRACT.md`
//! decisions A10 to A12): what belongs with a target, for a change or a
//! trace. Locations take their role from the edge that reached them. A call
//! edge is a fact only when the called name has exactly one definition in
//! scope; otherwise it is a candidate. The covering tests and their commands
//! come from `covering_tests`, so a hook addition and a reply agree.
use super::find::{
    Artifacts, detail_bytes, enclosing, line_text, max_definition_files, paths_under, range_of,
    reader, revision, use_sites, valid_relative,
};
use super::live::LiveFiles;
use super::*;
use airk_core::{
    agent_assist::{
        FileRole, TestsTarget,
        tools::{
            AgentToolError, EdgeBasis, LimitReached, LineRange, MAX_CHANGE_BYTES, Order, Outcome,
            Purpose, RELATED_SCHEMA, RelatedLocation, RelatedReply, RelatedRequest, RelatedRole,
            RelatedTarget, RelatedTest, query_name,
        },
    },
    code::terminal_call_name,
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

// Bounds are settings (decision A14; `airk-core/src/agent_assist/settings.rs`).
use airk_core::agent_assist::settings::usize_of;

/// Locations a reply names; the rest are counted in `more`.
fn max_locations() -> usize {
    usize_of(assist().related_locations)
}
fn max_seeds() -> usize {
    usize_of(assist().related_seeds)
}
fn max_callees() -> usize {
    usize_of(assist().related_callees)
}
fn max_callers() -> usize {
    usize_of(assist().related_callers)
}
fn max_candidates_per_name() -> usize {
    usize_of(assist().related_candidates_per_name)
}
fn max_tests() -> usize {
    usize_of(assist().related_tests)
}
fn trace_up() -> usize {
    usize_of(assist().related_trace_up)
}
fn trace_down() -> usize {
    usize_of(assist().related_trace_down)
}

/// A definition the reply is about.
#[derive(Clone)]
struct Seed {
    path: String,
    name: String,
    range: LineRange,
    first_line: Option<String>,
}

struct Candidate {
    location: RelatedLocation,
    first_line: Option<String>,
}

#[derive(Clone)]
struct Definition {
    path: String,
    name: String,
    range: LineRange,
    first_line: Option<String>,
    role: FileRole,
}

/// Definitions of one name in scope, looked up once a request.
#[derive(Default)]
struct Definitions {
    by_name: HashMap<String, Vec<Definition>>,
}

impl Kernel {
    /// `related_code` within its time limit: 15 s, or the caller's deadline up to 30 s.
    pub fn related_code(&self, request: &RelatedRequest) -> Result<RelatedReply> {
        let settings = assist();
        let ms = request
            .deadline_ms
            .unwrap_or(settings.related_time_limit_ms);
        let max_deadline = settings.related_max_deadline_ms;
        if !(1..=max_deadline).contains(&ms) {
            return Err(AgentToolError::invalid(format!(
                "deadline_ms must be 1..{max_deadline}"
            )));
        }
        self.related_code_until(request, Instant::now() + Duration::from_millis(ms))
    }

    /// `related_code` with an explicit deadline, for the time-limit tests.
    pub fn related_code_until(
        &self,
        request: &RelatedRequest,
        deadline: Instant,
    ) -> Result<RelatedReply> {
        self.related_code_captured(request, deadline, &mut None)
    }

    pub(super) fn related_code_captured(
        &self,
        request: &RelatedRequest,
        deadline: Instant,
        capture: &mut Option<super::combined::Capture>,
    ) -> Result<RelatedReply> {
        let target = request
            .target
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty());
        let change = request
            .change
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty());
        match (target, change) {
            (Some(_), Some(_)) | (None, None) => {
                return Err(AgentToolError::invalid(
                    "give exactly one of target and change",
                ));
            }
            (Some(target), None) if target.len() > 4096 || target.contains('\0') => {
                return Err(AgentToolError::invalid(
                    "target must be 1..4096 bytes without NUL",
                ));
            }
            (None, Some(change)) if change.len() > MAX_CHANGE_BYTES || change.contains('\0') => {
                return Err(AgentToolError::invalid(format!(
                    "change must be 1..{MAX_CHANGE_BYTES} bytes without NUL"
                )));
            }
            _ => {}
        }
        let purpose = request.purpose.unwrap_or_default();
        let read = reader(self)?;
        let mut reply = RelatedReply {
            schema: RELATED_SCHEMA.into(),
            purpose,
            revision: revision(&read)?,
            outcome: Outcome::NothingFound,
            target: None,
            locations: Vec::new(),
            more: 0,
            tests: Vec::new(),
            commands: Vec::new(),
            changed: Vec::new(),
            order: Order::Rule,
            dropped: 0,
            limit_reached: None,
            note: None,
            settings: stamp(),
        };
        let mut artifacts = Artifacts::default();
        let mut definitions = Definitions::default();
        let seeds = match (target, change) {
            (Some(target), _) => {
                let allow_path_target = capture
                    .as_ref()
                    .is_none_or(|capture| capture.allow_path_target);
                match self.resolve_target(
                    &read,
                    &mut artifacts,
                    &mut definitions,
                    target,
                    allow_path_target,
                )? {
                    Ok(seeds) => seeds,
                    Err(outcome) => {
                        reply.outcome = outcome;
                        reply.note = Some(match outcome {
                            Outcome::NotIndexed => format!("{target} is not indexed."),
                            _ => format!("No indexed definition matches {target}."),
                        });
                        return Ok(reply);
                    }
                }
            }
            (None, Some(change)) => {
                self.resolve_change(&read, &mut artifacts, &mut definitions, change)?
            }
            (None, None) => unreachable!("validated above"),
        };
        let Some(first) = seeds.first().cloned() else {
            reply.note = Some("No indexed definition matches the change described.".into());
            return Ok(reply);
        };
        reply.target = Some(RelatedTarget {
            path: first.path.clone(),
            range: first.range,
            name: (!first.name.is_empty()).then(|| first.name.clone()),
        });

        let mut candidates = match purpose {
            Purpose::Change => {
                self.change_candidates(&read, &mut artifacts, &mut definitions, &seeds, deadline)?
            }
            Purpose::Trace => {
                self.trace_candidates(&read, &mut artifacts, &mut definitions, &first, deadline)?
            }
        };
        if Instant::now() >= deadline {
            reply.limit_reached = Some(LimitReached::Time);
        }
        let settings = assist();
        // Role weights, only when changed from the defaults: a stable reorder after the definitions.
        if settings.weights_changed() {
            candidates.sort_by(|a, b| {
                (a.location.role != RelatedRole::Definition)
                    .cmp(&(b.location.role != RelatedRole::Definition))
                    .then(
                        settings
                            .role_weight(b.location.file_role)
                            .total_cmp(&settings.role_weight(a.location.file_role)),
                    )
            });
        }
        if purpose == Purpose::Change {
            let text = match settings.model_query_source.as_str() {
                "name" => first.name.clone(),
                "definition" => first
                    .first_line
                    .clone()
                    .unwrap_or_else(|| first.name.clone()),
                _ => change.map_or_else(|| first.name.clone(), str::to_owned),
            };
            if self.model_order(&text, &mut candidates, deadline) {
                reply.order = Order::Model;
            }
        }

        let allocation = capture.as_ref().map(|capture| capture.allocation);
        let cap_locations = allocation.map_or_else(max_locations, |allocation| {
            max_locations().min(allocation.limit)
        });
        let mut live = LiveFiles::new(deadline, allocation);
        for (index, mut candidate) in candidates.into_iter().enumerate() {
            if reply.locations.len() == cap_locations {
                reply.more += 1;
                continue;
            }
            if Instant::now() >= deadline {
                reply.limit_reached = Some(LimitReached::Time);
                reply.more += 1;
                continue;
            }
            if !settings.live_check_at(index) {
                candidate.location.live = airk_core::agent_assist::tools::Live::Unchecked;
                if let Some(capture) = capture {
                    capture.ranges.push(candidate.location.range);
                }
                reply.locations.push(candidate.location);
                continue;
            }
            let Some((range, state)) = live.confirm(
                &read,
                &candidate.location.path,
                candidate.location.range,
                candidate.first_line.as_deref(),
                candidate.location.name.as_deref(),
            ) else {
                reply.dropped += 1;
                continue;
            };
            if let Some(capture) = capture {
                capture.ranges.push(candidate.location.range);
            }
            candidate.location.range = range;
            candidate.location.live = state;
            reply.locations.push(candidate.location);
        }

        // The tests that cover the target, and the commands that run only those.
        if Instant::now() < deadline
            && let Some(seed) = seeds.iter().find(|seed| {
                artifacts
                    .get(self, &read, &seed.path)
                    .is_ok_and(|a| test_catalog::role(&seed.path, &a.language) == FileRole::Source)
            })
            && let Ok(covering) = self.covering_tests(&TestsTarget {
                path: seed.path.clone(),
                symbol: (!seed.name.is_empty()).then(|| seed.name.clone()),
            })
        {
            reply.tests = covering
                .links
                .iter()
                .take(max_tests())
                .map(|link| RelatedTest {
                    path: link.path.clone(),
                    evidence: link.evidence,
                    tests: link.tests.iter().take(3).cloned().collect(),
                })
                .collect();
            reply.commands = covering
                .commands
                .into_iter()
                .filter(|command| {
                    command
                        .selects
                        .iter()
                        .any(|path| reply.tests.iter().any(|t| &t.path == path))
                })
                .take(3)
                .collect();
        }

        // What changed: cited files whose live bytes differ from the index (decision A15).
        let changed: BTreeSet<String> = live.changed().into_iter().collect();
        reply.changed = changed.into_iter().collect();
        reply.outcome = Outcome::Found;
        let cap = if request.detail {
            detail_bytes()
        } else {
            usize_of(settings.related_concise_bytes)
        };
        let cap = allocation.map_or(cap, |allocation| cap.min(allocation.max_bytes));
        while serde_json::to_vec(&reply)?.len() > cap && !reply.locations.is_empty() {
            reply.locations.pop();
            reply.more += 1;
            reply.limit_reached = Some(LimitReached::Size);
        }
        if let Some(capture) = capture {
            capture.ranges.truncate(reply.locations.len());
            capture.source_check_limited = live.limited();
        }
        Ok(reply)
    }

    /// `path`, `path:line` or a symbol name, as definitions. `Err` is an answer, not a failure.
    fn resolve_target(
        &self,
        read: &CurrentRead,
        artifacts: &mut Artifacts,
        definitions: &mut Definitions,
        target: &str,
        allow_path_target: bool,
    ) -> Result<std::result::Result<Vec<Seed>, Outcome>> {
        let (path, line) = match target.rsplit_once(':') {
            Some((path, line)) if line.chars().all(|c| c.is_ascii_digit()) && !line.is_empty() => {
                (path, line.parse::<usize>().ok())
            }
            _ => (target, None),
        };
        // An unqualified name is a symbol even when it cannot be opened
        // as a root-relative file under this selection. An explicit file
        // target still requires admitted path access below.
        let explicit_path = path.contains(['/', '\\']) || line.is_some();
        let indexed_file = !explicit_path
            && valid_relative(path)
            && read.accepts_path(path)
            && read.artifact(path)?.is_some();
        if explicit_path || indexed_file {
            if !allow_path_target {
                return Err(AgentToolError {
                    code: airk_core::agent_assist::tools::AgentToolErrorCode::OriginatingIndexRequired,
                    message: "Select the originating index for this file target.".into(),
                }.into());
            }
            if !valid_relative(path) {
                return Err(AgentToolError::invalid(
                    "target path must be collection-relative",
                ));
            }
            read.require_path(path)?;
            if read.artifact(path)?.is_none() {
                return Ok(Err(Outcome::NotIndexed));
            }
            let artifact = artifacts.get(self, read, path)?;
            if let Some(line) = line {
                return Ok(match enclosing(artifact, line) {
                    Some(fact) => Ok(vec![Seed {
                        path: path.to_owned(),
                        name: fact.name.clone(),
                        range: range_of(fact),
                        first_line: line_text(artifact, fact.start_line).map(str::to_owned),
                    }]),
                    None => Err(Outcome::NothingFound),
                });
            }
            // A file: its outermost definitions, in file order.
            let outer: Vec<_> = artifact
                .facts
                .iter()
                .filter(|fact| fact.kind == "definition")
                .filter(|fact| {
                    !artifact.facts.iter().any(|other| {
                        other.kind == "definition"
                            && !std::ptr::eq(*fact, other)
                            && other.start_line <= fact.start_line
                            && fact.end_line <= other.end_line
                            && (other.start_line, other.end_line)
                                != (fact.start_line, fact.end_line)
                    })
                })
                .take(max_seeds())
                .map(|fact| Seed {
                    path: path.to_owned(),
                    name: fact.name.clone(),
                    range: range_of(fact),
                    first_line: line_text(artifact, fact.start_line).map(str::to_owned),
                })
                .collect();
            return Ok(if outer.is_empty() {
                Err(Outcome::NothingFound)
            } else {
                Ok(outer)
            });
        }
        let Some(name) = query_name(target) else {
            return Ok(Err(Outcome::NothingFound));
        };
        let found = self.definitions_of(read, artifacts, definitions, name)?;
        Ok(if found.is_empty() {
            Err(Outcome::NothingFound)
        } else {
            Ok(found.into_iter().take(max_seeds()).map(seed_of).collect())
        })
    }

    /// The definitions a change sentence names, else the definitions around its best text matches.
    fn resolve_change(
        &self,
        read: &CurrentRead,
        artifacts: &mut Artifacts,
        definitions: &mut Definitions,
        change: &str,
    ) -> Result<Vec<Seed>> {
        let mut seeds = Vec::new();
        let mut seen = BTreeSet::new();
        for word in change
            .split(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '`' | '"' | '\'')
            })
            .filter_map(query_name)
            .filter(|word| usable_name(word))
            .take(24)
        {
            if seeds.len() == max_seeds() || !seen.insert(word.to_owned()) {
                continue;
            }
            if let Some(found) = self
                .definitions_of(read, artifacts, definitions, word)?
                .into_iter()
                .next()
            {
                seeds.push(seed_of(found));
            }
        }
        if seeds.is_empty() {
            let response = self.search(&SearchQuery {
                text: change.to_owned(),
                path_prefix: None,
                limit: 8,
                max_bytes: 65_536,
            })?;
            for hit in response.hits {
                if seeds.len() == 2 {
                    break;
                }
                let artifact = artifacts.get(self, read, &hit.citation.path)?;
                if let Some(fact) = enclosing(artifact, hit.citation.start_line)
                    && !seeds
                        .iter()
                        .any(|s: &Seed| s.path == hit.citation.path && s.range == range_of(fact))
                {
                    seeds.push(Seed {
                        path: hit.citation.path.clone(),
                        name: fact.name.clone(),
                        range: range_of(fact),
                        first_line: line_text(artifact, fact.start_line).map(str::to_owned),
                    });
                }
            }
        }
        Ok(seeds)
    }

    /// Every definition of `name` in scope, source first, then by path and line; cached.
    fn definitions_of(
        &self,
        read: &CurrentRead,
        artifacts: &mut Artifacts,
        definitions: &mut Definitions,
        name: &str,
    ) -> Result<Vec<Definition>> {
        if let Some(found) = definitions.by_name.get(name) {
            return Ok(found.clone());
        }
        let (paths, _) = paths_under(read, Lookup::FactName(name), "", max_definition_files())?;
        let mut found = Vec::new();
        for path in paths {
            let artifact = artifacts.get(self, read, &path)?;
            let role = test_catalog::role(&path, &artifact.language);
            for fact in artifact
                .facts
                .iter()
                .filter(|fact| fact.kind == "definition" && fact.name == name)
            {
                found.push(Definition {
                    path: path.clone(),
                    name: fact.name.clone(),
                    range: range_of(fact),
                    first_line: line_text(artifact, fact.start_line).map(str::to_owned),
                    role,
                });
            }
        }
        found.sort_by(|a, b| (a.role, &a.path, a.range).cmp(&(b.role, &b.path, b.range)));
        definitions.by_name.insert(name.to_owned(), found.clone());
        Ok(found)
    }

    /// Names a definition calls, in file order, without repeats.
    fn callees(
        &self,
        read: &CurrentRead,
        artifacts: &mut Artifacts,
        seed: &Seed,
    ) -> Result<Vec<String>> {
        let artifact = artifacts.get(self, read, &seed.path)?;
        let mut names = Vec::new();
        for fact in &artifact.facts {
            if fact.start_line < seed.range.start || fact.start_line > seed.range.end {
                continue;
            }
            if let Some(code) = &fact.code
                && let Some(name) = terminal_call_name(code, &fact.kind)
                && name != seed.name
                && usable_name(name)
                && !names.iter().any(|n| n == name)
            {
                names.push(name.to_owned());
            }
        }
        Ok(names)
    }

    /// The definitions that call `name`, by the call facts of the files the posting names.
    fn callers(
        &self,
        read: &CurrentRead,
        artifacts: &mut Artifacts,
        name: &str,
        deadline: Instant,
    ) -> Result<Vec<Definition>> {
        let (paths, _) = paths_under(read, Lookup::FactName(name), "", max_definition_files())?;
        let mut found: Vec<Definition> = Vec::new();
        for path in paths {
            if Instant::now() >= deadline {
                break;
            }
            let artifact = artifacts.get(self, read, &path)?;
            let role = test_catalog::role(&path, &artifact.language);
            for fact in &artifact.facts {
                let Some(code) = &fact.code else { continue };
                if terminal_call_name(code, &fact.kind) != Some(name) {
                    continue;
                }
                let Some(outer) = enclosing(artifact, fact.start_line) else {
                    continue;
                };
                let range = range_of(outer);
                if outer.name == name || found.iter().any(|d| d.path == path && d.range == range) {
                    continue;
                }
                found.push(Definition {
                    path: path.clone(),
                    name: outer.name.clone(),
                    range,
                    first_line: line_text(artifact, outer.start_line).map(str::to_owned),
                    role,
                });
            }
        }
        found.sort_by(|a, b| (a.role, &a.path, a.range).cmp(&(b.role, &b.path, b.range)));
        Ok(found)
    }

    fn change_candidates(
        &self,
        read: &CurrentRead,
        artifacts: &mut Artifacts,
        definitions: &mut Definitions,
        seeds: &[Seed],
        deadline: Instant,
    ) -> Result<Vec<Candidate>> {
        let mut out: Vec<Candidate> = Vec::new();
        let push = |out: &mut Vec<Candidate>, candidate: Candidate| {
            let duplicate = out.iter().any(|c| {
                c.location.path == candidate.location.path
                    && c.location.range == candidate.location.range
            });
            if !duplicate {
                out.push(candidate);
            }
        };
        for seed in seeds {
            let artifact = artifacts.get(self, read, &seed.path)?;
            let role = test_catalog::role(&seed.path, &artifact.language);
            push(
                &mut out,
                Candidate {
                    first_line: seed.first_line.clone(),
                    location: location(
                        &seed.path,
                        seed.range,
                        &seed.name,
                        RelatedRole::Definition,
                        role,
                        format!("defines {}", seed.name),
                        EdgeBasis::Fact,
                    ),
                },
            );
        }
        for seed in seeds {
            if Instant::now() >= deadline {
                break;
            }
            let unique = self
                .definitions_of(read, artifacts, definitions, &seed.name)?
                .len()
                == 1;
            for caller in self
                .callers(read, artifacts, &seed.name, deadline)?
                .into_iter()
                .filter(|caller| caller.role != FileRole::Test)
                .take(max_callers())
            {
                let basis = if unique {
                    EdgeBasis::Fact
                } else {
                    EdgeBasis::Candidate
                };
                push(
                    &mut out,
                    Candidate {
                        first_line: caller.first_line.clone(),
                        location: location(
                            &caller.path,
                            caller.range,
                            &caller.name,
                            RelatedRole::Caller,
                            caller.role,
                            format!("{} calls {}", caller.name, seed.name),
                            basis,
                        ),
                    },
                );
            }
            for callee in self
                .callees(read, artifacts, seed)?
                .into_iter()
                .take(max_callees())
            {
                if Instant::now() >= deadline {
                    break;
                }
                let found = self.definitions_of(read, artifacts, definitions, &callee)?;
                let basis = if found.len() == 1 {
                    EdgeBasis::Fact
                } else {
                    EdgeBasis::Candidate
                };
                let count = found.len();
                for definition in found.into_iter().take(max_candidates_per_name()) {
                    let why = if count == 1 {
                        format!("{} calls {}", seed.name, callee)
                    } else {
                        format!("{} calls {}; one of {count} definitions", seed.name, callee)
                    };
                    push(
                        &mut out,
                        Candidate {
                            first_line: definition.first_line.clone(),
                            location: location(
                                &definition.path,
                                definition.range,
                                &definition.name,
                                RelatedRole::Callee,
                                definition.role,
                                why,
                                basis,
                            ),
                        },
                    );
                }
            }
            // Configuration, build files and documents that name it.
            if Instant::now() < deadline {
                let (sites, _) = use_sites(self, read, artifacts, &seed.name, None, deadline)?;
                let mut configuration = 0;
                let mut documents = 0;
                for (path, line) in sites {
                    let artifact = artifacts.get(self, read, &path)?;
                    let file_role = test_catalog::role(&path, &artifact.language);
                    let role = match file_role {
                        FileRole::Configuration | FileRole::Build if configuration < 2 => {
                            configuration += 1;
                            RelatedRole::Configuration
                        }
                        FileRole::Document if documents < 2 => {
                            documents += 1;
                            RelatedRole::Document
                        }
                        _ => continue,
                    };
                    let (range, name, first_line) = match enclosing(artifact, line) {
                        Some(fact) => (
                            range_of(fact),
                            fact.name.clone(),
                            line_text(artifact, fact.start_line).map(str::to_owned),
                        ),
                        None => (
                            LineRange {
                                start: line,
                                end: line,
                            },
                            String::new(),
                            line_text(artifact, line).map(str::to_owned),
                        ),
                    };
                    push(
                        &mut out,
                        Candidate {
                            first_line,
                            location: location(
                                &path,
                                range,
                                &name,
                                role,
                                file_role,
                                format!("names {}", seed.name),
                                EdgeBasis::Fact,
                            ),
                        },
                    );
                }
            }
        }
        // By rule: role, facts before candidates, then path and line. Definitions stay first.
        out.sort_by(|a, b| {
            (
                a.location.role,
                a.location.basis,
                &a.location.path,
                a.location.range,
            )
                .cmp(&(
                    b.location.role,
                    b.location.basis,
                    &b.location.path,
                    b.location.range,
                ))
        });
        Ok(out)
    }

    /// The path through the code: unique callers up to the entry point, the target, then the first
    /// callee with one definition at each step, down to the outcome.
    fn trace_candidates(
        &self,
        read: &CurrentRead,
        artifacts: &mut Artifacts,
        definitions: &mut Definitions,
        first: &Seed,
        deadline: Instant,
    ) -> Result<Vec<Candidate>> {
        let mut up: Vec<Seed> = Vec::new();
        let mut current = first.clone();
        for _ in 0..trace_up() {
            if Instant::now() >= deadline {
                break;
            }
            let callers: Vec<_> = self
                .callers(read, artifacts, &current.name, deadline)?
                .into_iter()
                .filter(|c| c.role != FileRole::Test)
                .collect();
            let [caller] = callers.as_slice() else { break };
            if up
                .iter()
                .chain([first])
                .any(|s| s.path == caller.path && s.range == caller.range)
            {
                break;
            }
            current = seed_of(caller.clone());
            up.push(current.clone());
        }
        up.reverse();
        let mut steps = up;
        steps.push(first.clone());
        let mut current = first.clone();
        for _ in 0..trace_down() {
            if Instant::now() >= deadline {
                break;
            }
            let mut next = None;
            for callee in self.callees(read, artifacts, &current)? {
                let found = self.definitions_of(read, artifacts, definitions, &callee)?;
                if let [only] = found.as_slice()
                    && !steps
                        .iter()
                        .any(|s| s.path == only.path && s.range == only.range)
                {
                    next = Some(seed_of(only.clone()));
                    break;
                }
            }
            let Some(step) = next else { break };
            steps.push(step.clone());
            current = step;
        }
        let mut out = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            let artifact = artifacts.get(self, read, &step.path)?;
            let why = match steps.get(index + 1) {
                Some(next) => format!("step {}: {} calls {}", index + 1, step.name, next.name),
                None => format!("step {}: {}", index + 1, step.name),
            };
            out.push(Candidate {
                first_line: step.first_line.clone(),
                location: location(
                    &step.path,
                    step.range,
                    &step.name,
                    RelatedRole::Step,
                    test_catalog::role(&step.path, &artifact.language),
                    why,
                    EdgeBasis::Fact,
                ),
            });
        }
        Ok(out)
    }

    /// The local model's order of the files a query matches, through the canonical Focus path:
    /// `None` unless the model is allowed for this caller (`model.related`, `model.hook`,
    /// `model.find`), loaded, there are enough candidates, and enough time remains
    /// (decision A12, settings A14).
    pub(super) fn model_rank(
        &self,
        text: &str,
        candidates: usize,
        deadline: Instant,
    ) -> Option<HashMap<String, usize>> {
        let settings = assist();
        let allowed = match caller() {
            Caller::Hook { model } => model && settings.model_hook,
            Caller::Tool => true,
        };
        let reserve = Duration::from_millis(settings.model_reserve_ms);
        if !allowed
            || candidates < usize_of(settings.model_min_candidates)
            || self.arbiter_context.is_none()
            || Instant::now() + reserve >= deadline
        {
            return None;
        }
        let phrased = format!("{}{text}", settings.instruction_prefix());
        let query = SearchQuery {
            text: phrased
                .chars()
                .take(usize_of(settings.model_query_chars))
                .collect(),
            path_prefix: None,
            limit: usize_of(settings.model_max_candidates),
            max_bytes: usize_of(settings.model_total_bytes),
        };
        let response = self
            .search_response_with_filters(
                &query,
                crate::current::CurrentSearchMode::Default,
                None,
                &airk_core::SearchFilters::default(),
            )
            .ok()?;
        let applied = response
            .focus
            .as_ref()
            .and_then(|focus| focus.receipt())
            .is_some_and(|receipt| receipt.applied);
        if !applied || Instant::now() >= deadline {
            return None;
        }
        let mut rank: HashMap<String, usize> = HashMap::new();
        for (index, hit) in response.hits.into_iter().enumerate() {
            rank.entry(hit.citation.path).or_insert(index);
        }
        Some(rank)
    }

    /// Reorder candidates by the model (`model.order`: replace, or blend with the rule's order by
    /// `model.blendWeight`); definitions first when `model.definitionsFirst`; then `model.keep`.
    fn model_order(&self, text: &str, candidates: &mut Vec<Candidate>, deadline: Instant) -> bool {
        let settings = assist();
        if !settings.model_related && caller() == Caller::Tool {
            return false;
        }
        let Some(rank) = self.model_rank(text, candidates.len(), deadline) else {
            return false;
        };
        let blend = settings.model_order == "blend";
        let weight = settings.model_blend_weight;
        let first = settings.model_definitions_first;
        let mut keyed: Vec<(bool, f64, usize, Candidate)> = candidates
            .drain(..)
            .enumerate()
            .map(|(rule, c)| {
                let model = rank
                    .get(c.location.path.as_str())
                    .copied()
                    .unwrap_or(usize::MAX / 2) as f64;
                let score = if blend {
                    weight * model + (1.0 - weight) * rule as f64
                } else {
                    model
                };
                (
                    first && c.location.role != RelatedRole::Definition,
                    score,
                    rule,
                    c,
                )
            })
            .collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        candidates.extend(keyed.into_iter().map(|(_, _, _, c)| c));
        let keep = usize_of(settings.model_keep);
        if keep > 0 && candidates.len() > keep {
            candidates.truncate(keep);
        }
        true
    }
}

fn seed_of(definition: Definition) -> Seed {
    Seed {
        path: definition.path,
        name: definition.name,
        range: definition.range,
        first_line: definition.first_line,
    }
}

fn location(
    path: &str,
    range: LineRange,
    name: &str,
    role: RelatedRole,
    file_role: FileRole,
    why: String,
    basis: EdgeBasis,
) -> RelatedLocation {
    RelatedLocation {
        path: path.to_owned(),
        range,
        name: (!name.is_empty()).then(|| name.to_owned()),
        role,
        file_role,
        why,
        basis,
        live: airk_core::agent_assist::tools::Live::Current,
    }
}

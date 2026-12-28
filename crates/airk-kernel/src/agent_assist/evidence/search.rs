// SPDX-License-Identifier: Apache-2.0
//! One member's search: which rows match, their order, and the details of the
//! rows that are returned (read contract, section 2 and row 16).
//!
//! A leg applies eligibility (base, selection, permanent policy and result
//! filters) and then the actual match before anything is counted. The work
//! that finds a match has its own bound, so a near miss never uses up a match,
//! and every bound that ends the work is disclosed. Matches are kept as light
//! rows, ordered by their keys, and only the returned ones are built.
use super::{
    Cut, Stopped, bounded, definition_of, digest, exact_in, file_staleness, folded, json_bytes,
    source_check, worksheet_cells,
};
use crate::{
    Kernel,
    agent_assist::{
        find::{Artifacts, enclosing, line_text, max_definition_files},
        identifiers,
    },
    project_profile::longest_state,
};
use airk_core::{
    Artifact, Chunk, DocumentLocation, Fact,
    agent_assist::{FileRole, test_catalog, tools::query_name},
    evidence_read::{
        EvidenceMember, EvidenceRefused, FilterNotice, LocatorKey, MAX_MEMBER_PAYLOAD_BYTES,
        MemberHit, MemberSearch, OrderKey, SearchInput, SearchResult, locator_key, order_key,
    },
    evidence_reference::reference_to,
    evidence_report::{EvidenceCitation, citable},
    identity::RevisionToken,
    lexical::terms,
    location_selection::Location,
    location_tree::{TreeRoot, split},
    project_profile::CitedSource,
    result_page::{HitKind, MatchMode, ResultCategory, ResultTotal},
    scoped_reads::CompiledReadScope,
    verification::SourceCheckState,
};
use airk_store::current::{
    CurrentRead,
    lexical::{
        CurrentLexicalCandidate, FileEligibility, MatchBounds, SelectedCorpus, SelectedMatches,
    },
    postings::Lookup,
};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
    time::Instant,
};

/// File-name matches one member collects, above the deepest page.
const MAX_FILE_MATCHES: usize = 1024;
/// Matches that the definition, the reference and the text leg each keep.
const MAX_MATCHES: usize = 4096;
/// Eligible passages that hold every query term and that one leg examines for
/// its actual match.
const MAX_PASSAGES: usize = 32 * 1024;
/// Eligible files that carry the name and that the definition leg examines.
/// Most of them only use it, and none of those is retained.
const MAX_NAMED_FILES: usize = 32 * 1024;
/// Stored bytes of the extracted files that one member's search retains.
const MAX_RETAINED_BYTES: u64 = 128 * 1024 * 1024;
/// What finding the categories of matches that the filters hid may use. It is
/// apart from every bound above, so a hidden match uses up none of them.
const MAX_FILTERED_CANDIDATES: usize = 1024;
const MAX_FILTERED_BYTES: u64 = 16 * 1024 * 1024;
/// Files one member checks live for one page, and the bytes it may hash.
const MAX_CHECKED_FILES: usize = 64;
const MAX_CHECKED_BYTES: u64 = 64 * 1024 * 1024;
/// BM25 constants of `airk.rank.selected-evidence/1`.
const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;

/// The bounds of one search. Tests lower them to count at and past each one.
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) definition_files: usize,
    pub(super) named_files: usize,
    pub(super) file_matches: usize,
    pub(super) matches: usize,
    pub(super) passages: usize,
    pub(super) retained_bytes: u64,
    pub(super) payload_bytes: u64,
}

impl Bounds {
    pub(super) fn service() -> Self {
        Self {
            definition_files: max_definition_files(),
            named_files: MAX_NAMED_FILES,
            file_matches: MAX_FILE_MATCHES,
            matches: MAX_MATCHES,
            passages: MAX_PASSAGES,
            retained_bytes: MAX_RETAINED_BYTES,
            payload_bytes: MAX_MEMBER_PAYLOAD_BYTES,
        }
    }
}

/// What the query text must be found as, line by line.
struct Matcher<'a> {
    query: &'a str,
    mode: MatchMode,
    folded: String,
    terms: BTreeSet<String>,
    /// The name asked for, when the query is one: its last segment.
    name: Option<&'a str>,
}

impl<'a> Matcher<'a> {
    fn new(input: &'a SearchInput) -> Self {
        let query = input.query.trim();
        Self {
            query,
            mode: input.match_mode,
            folded: folded(query),
            terms: terms(query),
            name: query_name(query),
        }
    }

    /// A line or cell that the text leg accepts.
    fn text(&self, text: &str) -> bool {
        match self.mode {
            MatchMode::Phrase => folded(text).contains(self.folded.as_str()),
            MatchMode::Exact => exact_in(text, self.query),
            MatchMode::Terms => terms(text).iter().any(|term| self.terms.contains(term)),
        }
    }

    /// A line or cell that uses the name. Only a search by terms accepts the
    /// last segment for the whole qualified name.
    fn reference(&self, text: &str) -> bool {
        self.name
            .is_some_and(|name| identifiers(text).any(|word| word == name))
            && (self.mode == MatchMode::Terms || self.text(text))
    }

    fn definition(&self, fact: &Fact) -> bool {
        fact.kind == "definition"
            && (fact.name == self.query
                || (self.mode == MatchMode::Terms && Some(fact.name.as_str()) == self.name)
                || fact
                    .code
                    .as_ref()
                    .is_some_and(|code| code.qualified_name == self.query))
    }

    fn file(&self, path: &str) -> bool {
        let file = path.rsplit('/').next().unwrap_or(path);
        if self.mode == MatchMode::Exact {
            return file == self.query || path == self.query;
        }
        let needle = self.query.to_lowercase();
        // A query with a separator names part of a path, not one file name.
        let within = if needle.contains('/') { path } else { file };
        within.to_lowercase().contains(&needle)
    }

    /// The lines of a file where the name's own definitions start, which are
    /// not uses of it.
    fn own_lines(
        &self,
        artifact: &Artifact,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<BTreeSet<usize>> {
        let mut own = BTreeSet::new();
        for fact in &artifact.facts {
            check()?;
            if fact.kind == "definition" && Some(fact.name.as_str()) == self.name {
                own.insert(fact.start_line);
            }
        }
        Ok(own)
    }

    /// The uses of the name in one passage: each line of a file that is cited
    /// by lines, or the passage itself with the first line that has one.
    fn uses(
        &self,
        artifact: &Artifact,
        own: &BTreeSet<usize>,
        local: usize,
        native: &DocumentLocation,
    ) -> Vec<(usize, DocumentLocation)> {
        let Some(chunk) = artifact.chunks.get(local) else {
            return Vec::new();
        };
        let lines = chunk
            .text
            .lines()
            .enumerate()
            .filter(|(_, text)| self.reference(text))
            .map(|(offset, _)| chunk.start_line + offset)
            .filter(|line| !own.contains(line));
        if matches!(native, DocumentLocation::Lines { .. }) {
            lines.map(|line| (line, one_line(line))).collect()
        } else {
            lines.take(1).map(|line| (line, native.clone())).collect()
        }
    }

    /// The line that holds the most distinct query terms, the first of equals.
    fn best_line(&self, passage: &str) -> Option<usize> {
        let (mut best, mut most) = (None, 0);
        for (offset, line) in passage.lines().enumerate() {
            let held = terms(line).intersection(&self.terms).count();
            if held > most {
                (best, most) = (Some(offset), held);
            }
            if most == self.terms.len() {
                break;
            }
        }
        best
    }

    /// Where the text leg's match is in one passage: the line that holds it,
    /// or the passage's own locator where lines are not the original one. A
    /// phrase or exact match is found on one line. The terms of a term match
    /// may be on several lines, so it is where most of them are. When only the
    /// passage's path holds them, it cites the passage whole.
    fn place(
        &self,
        chunk: &Chunk,
        native: &DocumentLocation,
    ) -> Option<(Option<usize>, DocumentLocation)> {
        let offset = match self.mode {
            MatchMode::Terms => self.best_line(&chunk.text),
            MatchMode::Phrase | MatchMode::Exact => {
                chunk.text.lines().position(|text| self.text(text))
            }
        };
        let line = offset.map(|offset| chunk.start_line + offset);
        if line.is_none() && self.mode != MatchMode::Terms {
            return None;
        }
        let location = match (native, line) {
            (DocumentLocation::Lines { .. }, Some(line)) => one_line(line),
            (native, _) => native.clone(),
        };
        Some((line, location))
    }
}

fn one_line(line: usize) -> DocumentLocation {
    DocumentLocation::Lines {
        start: line,
        end: line,
    }
}

/// Eligibility of each path for this read, decided once.
struct Eligible<'a> {
    roots: &'a [TreeRoot],
    narrowed: &'a CompiledReadScope,
    input: &'a SearchInput,
    known: HashMap<Arc<str>, Option<(ResultCategory, bool)>>,
}

impl Eligible<'_> {
    /// `None`: outside what this read selects. Otherwise the category and
    /// whether the filters admit it. It reads nothing, so it may run while the
    /// index is held.
    fn classify(
        &mut self,
        read: &CurrentRead,
        path: &str,
        language: &str,
    ) -> Option<(ResultCategory, bool)> {
        if let Some(known) = self.known.get(path) {
            return *known;
        }
        let decided = (read.accepts_path(path)
            && self.narrowed.allows_path(path)
            && split(self.roots, path).is_some())
        .then(|| {
            let category = ResultCategory::of(path, language);
            let admitted = self.input.filters.admits(category, language, path);
            (category, admitted)
        });
        self.known.insert(path.into(), decided);
        decided
    }

    /// The decision about a path that an earlier pass of this read met.
    fn known(&self, path: &str) -> Option<(ResultCategory, bool)> {
        self.known.get(path).copied().flatten()
    }
}

/// Where a kept match takes its details from.
#[derive(Clone, Copy)]
enum From {
    File,
    /// A definition, by its place in the file's facts.
    Fact(usize),
    /// A passage, by its place in the file, and the line that matched.
    Passage {
        local: usize,
        line: Option<usize>,
    },
}

/// One kept match before it is built, in relevance order.
struct Row {
    path: Arc<str>,
    category: ResultCategory,
    hit: HitKind,
    /// The original locator, when it can be cited exactly.
    location: Option<DocumentLocation>,
    from: From,
}

impl Row {
    fn key(&self) -> (Arc<str>, Option<LocatorKey>) {
        (self.path.clone(), self.location.as_ref().map(locator_key))
    }
}

/// The matches of one search, in relevance order. A file and original locator
/// has one row, and the first leg that found it is the most relevant.
#[derive(Default)]
struct Kept {
    seen: BTreeSet<(Arc<str>, Option<LocatorKey>)>,
    rows: Vec<Row>,
}

impl Kept {
    fn add(&mut self, row: Row) {
        if self.seen.insert(row.key()) {
            self.rows.push(row);
        }
    }

    /// Add one match of a leg that may still keep `slots` distinct ones. Only
    /// a match that is not known yet needs a slot. False when none is left.
    fn add_within(&mut self, row: Row, slots: &mut usize) -> bool {
        let key = row.key();
        if self.seen.contains(&key) {
            return true;
        }
        let Some(left) = slots.checked_sub(1) else {
            return false;
        };
        *slots = left;
        self.seen.insert(key);
        self.rows.push(row);
        true
    }
}

/// One definition with the place it takes: its file's role, then path and line.
type Defined = ((FileRole, Arc<str>, usize), Row);

/// A match that the filters hid, until its text is examined.
enum Hidden {
    Definition,
    Use(CurrentLexicalCandidate),
    Text(CurrentLexicalCandidate),
}

pub(super) struct Search<'a> {
    kernel: &'a Kernel,
    read: &'a CurrentRead,
    member: &'a EvidenceMember,
    input: &'a SearchInput,
    matcher: Matcher<'a>,
    bounds: Bounds,
    /// Bounds the live checks of the returned files.
    deadline: Instant,
    /// Asked before every step that may be one of many.
    stopped: Stopped,
    eligible: Eligible<'a>,
    artifacts: Artifacts,
    corpus: Option<SelectedCorpus>,
    kept: Kept,
    /// Categories of actual matches that the filters hid, and the candidates
    /// that are still to be examined.
    hidden: BTreeSet<ResultCategory>,
    hidden_candidates: Vec<(Arc<str>, Hidden)>,
    pub(super) cut: Cut,
}

impl<'a> Search<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        kernel: &'a Kernel,
        read: &'a CurrentRead,
        member: &'a EvidenceMember,
        narrowed: &'a CompiledReadScope,
        input: &'a SearchInput,
        bounds: Bounds,
        deadline: Instant,
        stopped: Stopped,
    ) -> Self {
        Self {
            kernel,
            read,
            member,
            input,
            matcher: Matcher::new(input),
            bounds,
            deadline,
            stopped,
            eligible: Eligible {
                roots: &member.roots,
                narrowed,
                input,
                known: HashMap::new(),
            },
            artifacts: Artifacts::within(bounds.retained_bytes),
            corpus: None,
            kept: Kept::default(),
            hidden: BTreeSet::new(),
            hidden_candidates: Vec::new(),
            cut: Cut::default(),
        }
    }

    /// The first `depth` rows in the requested order. `reserved` is what the
    /// member's gaps already use of its payload.
    pub(super) fn run(
        &mut self,
        revision: RevisionToken,
        depth: usize,
        reserved: u64,
    ) -> Result<MemberSearch> {
        let collected = match self.collect() {
            Ok(()) => self.find_hidden(),
            Err(error) => Err(error),
        };
        match collected {
            Ok(()) => {}
            // Time that ended the work is a cut, never an error, and what was
            // found by then stays.
            Err(_) if (self.stopped)() => self.cut.time = true,
            Err(error) => return Err(error),
        }
        let count = self.kept.rows.len() as u64;
        let filtered = (!self.hidden.is_empty()).then(|| FilterNotice {
            hid_every_match: self.kept.rows.is_empty() && !self.cut.any(),
            hidden: self
                .hidden
                .iter()
                .copied()
                .filter(|category| {
                    matches!(category, ResultCategory::Tests | ResultCategory::Documents)
                })
                .collect(),
        });
        let (hits, verification) = self.build(revision, depth, reserved)?;
        let complete = !self.cut.any();
        Ok(MemberSearch {
            hits,
            verification,
            total: if complete {
                ResultTotal::Exact { count }
            } else {
                ResultTotal::AtLeast { count }
            },
            stable: complete,
            filtered,
        })
    }

    /// Definitions, then files whose name matches, then references, then
    /// text, each in its own relevance order.
    fn collect(&mut self) -> Result<()> {
        let kind = self.input.kind;
        let wants = |wanted: HitKind| kind.is_none_or(|kind| kind == wanted);
        let query = self.matcher.query;
        let name = self.matcher.name;
        if wants(HitKind::Definition)
            && let Some(name) = name
        {
            self.definitions(name)?;
        }
        if wants(HitKind::File)
            && (kind == Some(HitKind::File) || query.contains(['.', '/']) || name.is_some())
        {
            self.files()?;
        }
        if wants(HitKind::Reference)
            && let Some(name) = name
        {
            // Every use holds the terms of what must be written there: the
            // name, or the whole query when it must match as written.
            let terms = self.matcher.mode == MatchMode::Terms;
            self.references(if terms { name } else { query })?;
        }
        if wants(HitKind::Text) && !self.matcher.terms.is_empty() {
            self.text()?;
        }
        Ok(())
    }

    /// An error once time is up, which [`Self::run`] turns into a time cut.
    fn check(&self) -> Result<()> {
        ensure!(!(self.stopped)(), "the search ran out of time");
        Ok(())
    }

    /// Retain one extracted file for the rest of this search. False when it
    /// would pass the byte bound, which is a cut.
    fn load(&mut self, path: &str) -> Result<bool> {
        let loaded = self.artifacts.reserve(self.kernel, self.read, path)?;
        self.cut.size |= !loaded;
        Ok(loaded)
    }

    fn admitted(&self, path: &str) -> Option<ResultCategory> {
        self.eligible
            .known(path)
            .and_then(|(category, admitted)| admitted.then_some(category))
    }

    /// Visit the selected files that a posting names, in path order, with
    /// whether the filters admit each, until `visit` returns false. It runs
    /// while the index is held, so `visit` must not reenter the reader.
    fn each_named(
        &mut self,
        lookup: Lookup<'_>,
        mut visit: impl FnMut(&mut Self, &str, ResultCategory, bool) -> bool,
    ) -> Result<()> {
        let (read, stopped) = (self.read, self.stopped.clone());
        read.walk_paths(
            lookup,
            "",
            move || stopped(),
            |path, language| {
                Ok(match self.eligible.classify(read, path, language) {
                    Some((category, admitted)) => visit(self, path, category, admitted),
                    None => true,
                })
            },
        )?;
        Ok(())
    }

    /// Source before tests and documents, then by path and line.
    fn definitions(&mut self, name: &str) -> Result<()> {
        // Only files that this read may use are counted or retained here.
        let mut named: Vec<Arc<str>> = Vec::new();
        let mut hidden = 0;
        self.each_named(Lookup::FactName(name), |search, path, _, admitted| {
            if !admitted {
                if hidden < MAX_FILTERED_CANDIDATES {
                    hidden += 1;
                    search
                        .hidden_candidates
                        .push((path.into(), Hidden::Definition));
                }
                return true;
            }
            if named.len() == search.bounds.named_files {
                search.cut.size = true;
                return false;
            }
            named.push(path.into());
            true
        })?;
        let mut found = Vec::new();
        let ended = self.defined_in(&named, &mut found);
        // What was found before the time ran out stays, in the same order.
        found.sort_by(|one, two| one.0.cmp(&two.0));
        for (_, row) in found {
            self.kept.add(row);
        }
        ended
    }

    /// The matching definitions of `named`, up to the bounds on their files
    /// and on themselves. Each is counted before it is retained, so a file
    /// with too many keeps its first ones.
    fn defined_in(&mut self, named: &[Arc<str>], found: &mut Vec<Defined>) -> Result<()> {
        let (mut files, mut seen) = (0, BTreeSet::new());
        for path in named {
            self.check()?;
            let Some(category) = self.admitted(path) else {
                continue;
            };
            if !self.load(path)? {
                return Ok(());
            }
            let artifact = self.artifacts.loaded(path)?;
            let mut places = Vec::new();
            for (place, fact) in artifact.facts.iter().enumerate() {
                self.check()?;
                if self.matcher.definition(fact) {
                    places.push((fact.start_line, place));
                }
            }
            if places.is_empty() {
                self.artifacts.release(path);
                continue;
            }
            places.sort_unstable();
            let role = test_catalog::role(path, &artifact.language);
            let mut first = true;
            for (start_line, place) in places {
                self.check()?;
                let row = Row {
                    path: path.clone(),
                    category,
                    hit: HitKind::Definition,
                    location: Some(artifact.facts[place].location.clone()).filter(citable),
                    from: From::Fact(place),
                };
                let key = row.key();
                if seen.contains(&key) {
                    continue;
                }
                // A file counts once a definition is found in it, never for a
                // fact of another kind that has the name.
                if (first && files == self.bounds.definition_files)
                    || seen.len() == self.bounds.matches
                {
                    self.cut.size = true;
                    return Ok(());
                }
                files += usize::from(std::mem::take(&mut first));
                seen.insert(key);
                found.push(((role, path.clone(), start_line), row));
            }
        }
        Ok(())
    }

    fn files(&mut self) -> Result<()> {
        let mut slots = self.bounds.file_matches;
        self.each_named(Lookup::Files, |search, path, category, admitted| {
            if !search.matcher.file(path) {
                return true;
            }
            if !admitted {
                search.hidden.insert(category);
                return true;
            }
            let row = Row {
                path: path.into(),
                category,
                hit: HitKind::File,
                location: None,
                from: From::File,
            };
            let kept = search.kept.add_within(row, &mut slots);
            search.cut.size |= !kept;
            kept
        })
    }

    /// The admitted passages that hold every term of `text`, over a corpus
    /// that this search decides once.
    fn passages(
        &mut self,
        text: &str,
        statistics: bool,
        hidden: fn(CurrentLexicalCandidate) -> Hidden,
    ) -> Result<(SelectedMatches, Weights)> {
        let (read, stopped) = (self.read, self.stopped.clone());
        let stopped = move || stopped();
        let corpus = match self.corpus.take() {
            Some(corpus) => corpus,
            None => read.selected_corpus(
                &mut |path, language| match self.eligible.classify(read, path, language) {
                    None => FileEligibility::Outside,
                    Some((_, false)) => FileEligibility::Filtered,
                    Some((_, true)) => FileEligibility::Admitted,
                },
                stopped.clone(),
            )?,
        };
        let mut found = read.selected_matches(
            &corpus,
            text,
            statistics,
            MatchBounds {
                matches: self.bounds.passages,
                filtered: MAX_FILTERED_CANDIDATES,
            },
            stopped,
        )?;
        let weights = Weights::new(corpus.chunks, corpus.length, &found.term_chunks);
        self.corpus = Some(corpus);
        self.cut.size |= !found.complete;
        for candidate in std::mem::take(&mut found.filtered) {
            let path = candidate.citation.path.as_str().into();
            self.hidden_candidates.push((path, hidden(candidate)));
        }
        Ok((found, weights))
    }

    /// Where the name is written outside its own definitions, by path and
    /// position. A document passage is one use at its original locator.
    fn references(&mut self, written: &str) -> Result<()> {
        if terms(written).is_empty() {
            return Ok(());
        }
        let (found, _) = self.passages(written, false, Hidden::Use)?;
        let mut passages = Vec::with_capacity(found.matches.len());
        for passage in found.matches {
            self.check()?;
            passages.push(passage.candidate);
        }
        passages.sort_by(|one, two| {
            (&one.citation.path, one.local).cmp(&(&two.citation.path, two.local))
        });
        let mut slots = self.bounds.matches;
        // The passages of one file follow each other.
        let mut file: Option<(Arc<str>, BTreeSet<usize>)> = None;
        for passage in passages {
            self.check()?;
            let path = passage.citation.path.as_str();
            let Some(category) = self.admitted(path) else {
                continue;
            };
            if !self.load(path)? {
                break;
            }
            let artifact = self.artifacts.loaded(path)?;
            let (path, own) = match file.take() {
                Some(known) if *known.0 == *path => known,
                _ => (
                    path.into(),
                    self.matcher.own_lines(artifact, &|| self.check())?,
                ),
            };
            let local = usize::try_from(passage.local)?;
            let uses = self
                .matcher
                .uses(artifact, &own, local, &passage.citation.location);
            for (line, location) in uses {
                self.check()?;
                let row = Row {
                    path: path.clone(),
                    category,
                    hit: HitKind::Reference,
                    location: Some(location).filter(citable),
                    from: From::Passage {
                        local,
                        line: Some(line),
                    },
                };
                if !self.kept.add_within(row, &mut slots) {
                    self.cut.size = true;
                    return Ok(());
                }
            }
            file = Some((path, own));
        }
        Ok(())
    }

    /// Passages that hold the query, ranked by BM25 over this member's
    /// eligible evidence only. They are examined best first, so the bounds
    /// keep the most relevant ones.
    fn text(&mut self) -> Result<()> {
        let (found, weights) = self.passages(self.matcher.query, true, Hidden::Text)?;
        let mut ranked: Vec<(f64, CurrentLexicalCandidate)> =
            Vec::with_capacity(found.matches.len());
        for passage in found.matches {
            self.check()?;
            ranked.push((weights.score(passage.length), passage.candidate));
        }
        ranked.sort_by(|one, two| {
            two.0.total_cmp(&one.0).then_with(|| {
                (&one.1.citation.path, one.1.local).cmp(&(&two.1.citation.path, two.1.local))
            })
        });
        let mut slots = self.bounds.matches;
        for (_, passage) in ranked {
            self.check()?;
            let path = &passage.citation.path;
            let Some(category) = self.admitted(path) else {
                continue;
            };
            if !self.load(path)? {
                break;
            }
            let local = usize::try_from(passage.local)?;
            let Some((line, location)) = self
                .artifacts
                .loaded(path)?
                .chunks
                .get(local)
                .and_then(|chunk| self.matcher.place(chunk, &passage.citation.location))
            else {
                continue;
            };
            let row = Row {
                path: path.as_str().into(),
                category,
                hit: HitKind::Text,
                location: Some(location).filter(citable),
                from: From::Passage { local, line },
            };
            if !self.kept.add_within(row, &mut slots) {
                self.cut.size = true;
                break;
            }
        }
        Ok(())
    }

    /// Which categories of actual matches the filters hid. It ends at its own
    /// bounds: a match past them is not reported, and nothing else changes.
    fn find_hidden(&mut self) -> Result<()> {
        let mut artifacts = Artifacts::within(MAX_FILTERED_BYTES);
        let mut file: Option<(Arc<str>, BTreeSet<usize>)> = None;
        for (path, candidate) in std::mem::take(&mut self.hidden_candidates) {
            // The visible rows are settled, so running out of time here only
            // leaves the notice out.
            if (self.stopped)() {
                break;
            }
            let Some((category, false)) = self.eligible.known(&path) else {
                continue;
            };
            if self.hidden.contains(&category) {
                continue;
            }
            // A match by terms is what the index found.
            let by_terms = self.matcher.mode == MatchMode::Terms;
            if !(by_terms && matches!(candidate, Hidden::Text(_))) {
                if !artifacts.reserve(self.kernel, self.read, &path)? {
                    break;
                }
                let artifact = artifacts.loaded(&path)?;
                let matched = match candidate {
                    Hidden::Definition => {
                        let mut defined = false;
                        for fact in &artifact.facts {
                            if (self.stopped)() {
                                return Ok(());
                            }
                            if self.matcher.definition(fact) {
                                defined = true;
                                break;
                            }
                        }
                        defined
                    }
                    Hidden::Use(one) => {
                        if file.as_ref().is_none_or(|(known, _)| *known != path) {
                            let Ok(own) = self.matcher.own_lines(artifact, &|| self.check()) else {
                                break;
                            };
                            file = Some((path.clone(), own));
                        }
                        let own = file.as_ref().map(|(_, own)| own);
                        let local = usize::try_from(one.local)?;
                        own.is_some_and(|own| {
                            !self
                                .matcher
                                .uses(artifact, own, local, &one.citation.location)
                                .is_empty()
                        })
                    }
                    Hidden::Text(one) => artifact
                        .chunks
                        .get(usize::try_from(one.local)?)
                        .is_some_and(|chunk| {
                            self.matcher.place(chunk, &one.citation.location).is_some()
                        }),
                };
                if !matched {
                    continue;
                }
            }
            self.hidden.insert(category);
        }
        Ok(())
    }

    /// Order the kept rows by their keys, then build, check and fit the first
    /// `depth` of them.
    fn build(
        &mut self,
        revision: RevisionToken,
        depth: usize,
        reserved: u64,
    ) -> Result<(Vec<MemberHit>, Vec<CitedSource>)> {
        let (read, member, order) = (self.read, self.member, self.input.order);
        let rows = std::mem::take(&mut self.kept.rows);
        let mut ordered: Vec<((OrderKey, usize), Location, &Row)> = Vec::with_capacity(rows.len());
        for (rank, row) in rows.iter().enumerate() {
            // Without every key there is no order, so no row is a first one.
            if (self.stopped)() {
                self.cut.time = true;
                return Ok((Vec::new(), Vec::new()));
            }
            let Some((root, relative)) = split(&member.roots, &row.path) else {
                continue;
            };
            let locator = || row.location.as_ref().map(locator_key);
            let key = order_key(order, row.category, root.source_root_id, relative, locator);
            let at = Location {
                index_id: member.index_id,
                source_root_id: root.source_root_id,
                path: relative.into(),
            };
            ordered.push(((key, rank), at, row));
        }
        // Each row has its own rank, which settles every tie.
        ordered.sort_by(|one, two| one.0.cmp(&two.0));
        // Each returned file is checked live once, within a fixed budget; a
        // file past the budget says so instead of claiming a check.
        let mut budget = (MAX_CHECKED_FILES, MAX_CHECKED_BYTES);
        let mut checked: BTreeMap<Location, SourceCheckState> = BTreeMap::new();
        let longest = longest_state()?;
        let mut left = self.bounds.payload_bytes.saturating_sub(reserved);
        let mut hits = Vec::with_capacity(depth.min(ordered.len()));
        for ((_, rank), at, row) in ordered.into_iter().take(depth) {
            if (self.stopped)() {
                self.cut.time = true;
                break;
            }
            let mut hit = MemberHit {
                rank: u32::try_from(rank).unwrap_or(u32::MAX),
                result: self.result(revision, at.clone(), row)?,
            };
            let mut size = json_bytes(&hit)? + 1;
            let check = if checked.contains_key(&at) {
                None
            } else {
                // What the file says now must not decide whether its row fits.
                size += json_bytes(&CitedSource {
                    at: at.clone(),
                    check: longest,
                })? + 1;
                Some(at.clone())
            };
            // A prefix that does not fit ends here and is not continued.
            if size > left {
                self.cut.size = true;
                break;
            }
            left -= size;
            let state = if let Some(at) = check {
                let state = source_check(
                    read,
                    &self.kernel.remembered_folders(),
                    &row.path,
                    self.deadline,
                    &mut budget,
                );
                checked.insert(at, state);
                state
            } else {
                checked[&at]
            };
            // F7-B2-6: a live `Matched` check proves the indexed bytes match
            // now, clearing stored staleness without ever growing the reply.
            if state == SourceCheckState::Matched {
                hit.result.staleness = None;
            }
            hits.push(hit);
        }
        let verification = checked
            .into_iter()
            .map(|(at, check)| CitedSource { at, check })
            .collect();
        Ok((hits, verification))
    }

    fn result(&self, revision: RevisionToken, at: Location, row: &Row) -> Result<SearchResult> {
        let detail = self.input.detail;
        let (content_hash, text, definition, cells) = match row.from {
            From::File => {
                let compact = self
                    .read
                    .artifact(&row.path)?
                    .ok_or(EvidenceRefused::LocationNotFound)?;
                (compact.content_hash, None, None, None)
            }
            From::Fact(place) => {
                let artifact = self.artifacts.loaded(&row.path)?;
                let fact = &artifact.facts[place];
                (
                    artifact.content_hash.clone(),
                    line_text(artifact, fact.start_line).map(bounded),
                    Some(definition_of(fact, detail)),
                    None,
                )
            }
            From::Passage { local, line } => {
                let artifact = self.artifacts.loaded(&row.path)?;
                let chunk = &artifact.chunks[local];
                let holds = |text: &str| match row.hit {
                    HitKind::Reference => self.matcher.reference(text),
                    _ => self.matcher.text(text),
                };
                (
                    artifact.content_hash.clone(),
                    line.and_then(|line| chunk.text.lines().nth(line - chunk.start_line))
                        .map(bounded),
                    enclosing(artifact, line.unwrap_or(chunk.start_line))
                        .map(|fact| definition_of(fact, detail)),
                    row.location
                        .as_ref()
                        .and_then(|location| worksheet_cells(artifact, location, &holds)),
                )
            }
        };
        let content_hash = digest(&content_hash)?;
        let citation = row.location.clone().and_then(|location| {
            EvidenceCitation::new(at.clone(), revision, content_hash, location.clone(), cells)
                .or_else(|_| {
                    // The row is exact without its cells.
                    EvidenceCitation::new(at.clone(), revision, content_hash, location, None)
                })
                .ok()
        });
        let staleness = file_staleness(self.read, self.member, &row.path, None)?;
        Ok(SearchResult {
            at,
            path: row.path.to_string(),
            revision,
            content_hash,
            category: row.category,
            hit: row.hit,
            text,
            definition,
            reference: citation.as_ref().and_then(reference_to),
            citation,
            staleness,
        })
    }
}

/// BM25 over the admitted units. The index holds each term of a unit once and
/// every match holds every term, so the inverse document frequencies are one
/// common factor and only a unit's length differs.
struct Weights {
    weight: f64,
    average: f64,
}

impl Weights {
    fn new(chunks: u64, length: u64, term_chunks: &[(String, u64)]) -> Self {
        let chunks = chunks as f64;
        Self {
            weight: term_chunks
                .iter()
                .map(|(_, holding)| {
                    let holding = *holding as f64;
                    (1.0 + (chunks - holding + 0.5) / (holding + 0.5)).ln()
                })
                .sum(),
            average: length as f64 / chunks.max(1.0),
        }
    }

    fn score(&self, length: u64) -> f64 {
        let norm = 1.0 - BM25_B + BM25_B * length as f64 / self.average.max(f64::MIN_POSITIVE);
        self.weight * (BM25_K1 + 1.0) / (1.0 + BM25_K1 * norm)
    }
}

#[cfg(test)]
mod tests;

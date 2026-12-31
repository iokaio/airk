// SPDX-License-Identifier: Apache-2.0
//! One member's answers to the lookups of a map of a change
//! (`airk-core/src/change_map/member.rs`).
//!
//! Every file passes the selection before anything of it is read, counted or
//! returned, and a bound counts only admitted work. Uses, conditions and ties
//! come from one parse of the indexed source (`change_facts`). A name is bound
//! when its file or an import of its language ties it to one definition; a
//! spelling alone binds nothing. Any bound, and running out of time, makes the
//! one lookup it ends incomplete.
use super::{Cut, Stopped, digest, encloses, holds_file, json_bytes, own_spelling, source_check};
use crate::{Kernel, agent_assist::identifiers};
use airk_core::{
    Artifact, DocumentLocation, Fact,
    agent_assist::{FileRole, test_catalog},
    change_map::{
        member::{
            Binding, CitedCells, CitedFile, ComponentOwner, DefinitionSite, Definitions, Found,
            Guard, LineSite, MAX_CHECKED_FILES, MAX_LOOKUPS, MapEvidence, MapLookup, MemberMap,
            MemberMapAsk, MemberRenamedImport, PathMatch, PlacesOutside, Reference, UseKind,
        },
        names_symbol,
    },
    evidence_read::{EvidenceMember, EvidenceRefused},
    evidence_report::{EvidenceCitation, citable},
    identity::{RevisionToken, Sha256Digest},
    index_catalog::SourceRootId,
    location_selection::Location,
    location_tree::split,
    project_profile::{CitedSource, MAX_CLAIM_TEXT, Subject, SubjectKind},
    read_scope::ReadAudience,
    scoped_reads::CompiledReadScope,
};
use airk_ingest::syntax::change_facts::{
    self, Origin, Parsed, SourceFacts, Tie, WrittenGuards, WrittenUse, finds_every_call,
};
use airk_store::current::{
    CurrentRead,
    lexical::{FileEligibility, MatchBounds, SelectedCorpus},
    postings::{AdmittedFiles, Lookup},
};
use anyhow::{Result, ensure};
use modules::Module;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::ControlFlow,
    rc::Rc,
    time::Instant,
};
use text::{Term, cited_cells, words};

mod modules;
mod text;

/// Admitted files that carry a name, and passages that hold its words.
const MAX_NAMED_FILES: usize = 32 * 1024;
/// Files outside the selection that may be read to say that a name is there.
const MAX_FILES_ELSEWHERE: usize = 8;
const MAX_PASSAGES: usize = 32 * 1024;
/// Files that one lookup reads in full.
const MAX_READ_FILES: usize = 4096;
/// Source and stored extraction that one batch of lookups reads.
const MAX_READ_BYTES: u64 = 256 * 1024 * 1024;
/// Stored extraction held at one time.
const MAX_HELD_BYTES: u64 = 64 * 1024 * 1024;
/// Declarations kept before those in source code are preferred.
const MAX_DECLARED: usize = 256;
/// What an answer that was cut needs of the payload.
const CUT_ANSWER_BYTES: u64 = 128;
/// Bytes that the live checks of one batch may hash.
const MAX_CHECKED_BYTES: u64 = 64 * 1024 * 1024;

/// The bounds of one batch. Tests lower them to reach each one.
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) named_files: usize,
    pub(super) passages: usize,
    pub(super) read_files: usize,
    pub(super) read_bytes: u64,
}

impl Bounds {
    pub(super) fn service() -> Self {
        Self {
            named_files: MAX_NAMED_FILES,
            passages: MAX_PASSAGES,
            read_files: MAX_READ_FILES,
            read_bytes: MAX_READ_BYTES,
        }
    }
}

/// One admitted, or at least authorized, file.
struct File {
    path: String,
    at: Location,
    language: String,
    role: FileRole,
    hash: Sha256Digest,
}

pub(super) struct Maps<'a> {
    kernel: &'a Kernel,
    read: &'a CurrentRead,
    member: &'a EvidenceMember,
    narrowed: &'a CompiledReadScope,
    revision: RevisionToken,
    bounds: Bounds,
    /// Bounds the live checks.
    deadline: Instant,
    stopped: Stopped,
    corpus: Option<SelectedCorpus>,
    admitted: Option<Rc<AdmittedFiles>>,
    held: HashMap<String, Rc<Artifact>>,
    held_bytes: u64,
    /// Definitions by their file and their place among its facts.
    sites: HashMap<(String, usize), DefinitionSite>,
    /// What a file says about a module, or about a name that it exports.
    /// What a file says about a name, for an asker that is a test below it or
    /// not.
    says: HashMap<(String, String, bool), bool>,
    /// Bytes read by the batch.
    bytes: u64,
    /// Entries of the index that the batch looked at for a name.
    looked_at: u64,
    /// Whether the lookup in progress is still complete.
    complete: bool,
    pub(super) cut: Cut,
}

impl<'a> Maps<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        kernel: &'a Kernel,
        read: &'a CurrentRead,
        member: &'a EvidenceMember,
        narrowed: &'a CompiledReadScope,
        revision: RevisionToken,
        bounds: Bounds,
        deadline: Instant,
        stopped: Stopped,
    ) -> Self {
        Self {
            kernel,
            read,
            member,
            narrowed,
            revision,
            bounds,
            deadline,
            stopped,
            corpus: None,
            admitted: None,
            held: HashMap::new(),
            held_bytes: 0,
            sites: HashMap::new(),
            says: HashMap::new(),
            bytes: 0,
            looked_at: 0,
            complete: true,
            cut: Cut::default(),
        }
    }

    /// Every answer in the order of the questions, within `max_bytes` of
    /// serialized output.
    pub(super) fn run(&mut self, ask: &MemberMapAsk, max_bytes: u64) -> Result<MemberMap> {
        ensure!(
            ask.lookups.len() <= MAX_LOOKUPS && ask.checks.len() <= MAX_CHECKED_FILES,
            EvidenceRefused::InvalidArguments
        );
        let mut answered = MemberMap::default();
        let mut left = max_bytes;
        for (position, lookup) in ask.lookups.iter().enumerate() {
            self.complete = true;
            let mut answer = if (self.stopped)() {
                self.cut.time = true;
                cut_answer(lookup)
            } else {
                match self.answer(lookup) {
                    Ok(answer) => answer,
                    // Time that ended the work is a cut, never an error.
                    Err(_) if (self.stopped)() => {
                        self.cut.time = true;
                        cut_answer(lookup)
                    }
                    Err(error) => return Err(error),
                }
            };
            self.cut.size |= !self.complete && !self.cut.time;
            // The questions after this one always have room to say that they
            // were cut.
            let after = CUT_ANSWER_BYTES * (ask.lookups.len() - position) as u64;
            let room = left.saturating_sub(after);
            while json_bytes(&answer)? > room {
                self.cut.size = true;
                if !shorten(&mut answer) {
                    answer = cut_answer(lookup);
                    break;
                }
            }
            left = left.saturating_sub(json_bytes(&answer)? + 1);
            answered.answers.push(answer);
        }
        let mut budget = (MAX_CHECKED_FILES, MAX_CHECKED_BYTES);
        let remembered = self.kernel.remembered_folders();
        for at in &ask.checks {
            let path = own_spelling(&self.member.roots, at)
                .filter(|path| self.admits(path))
                .ok_or(EvidenceRefused::LocationNotFound)?;
            let check = source_check(self.read, &remembered, &path, self.deadline, &mut budget);
            answered.verification.push(CitedSource {
                at: at.clone(),
                check,
            });
        }
        Ok(answered)
    }

    fn answer(&mut self, lookup: &MapLookup) -> Result<MapEvidence> {
        Ok(match lookup {
            MapLookup::Definitions { written, max } => {
                MapEvidence::Definitions(self.definitions(written, *max as usize)?)
            }
            MapLookup::Path { path, line, max } => {
                MapEvidence::Path(self.path(path, *line, *max as usize)?)
            }
            MapLookup::References { target, max } => self.references(target, *max as usize)?,
            MapLookup::Calls { definition, max } => {
                MapEvidence::Calls(self.calls(definition, *max as usize)?)
            }
            MapLookup::Component { at } => {
                let owner = self.component(at)?;
                MapEvidence::Component(match owner {
                    _ if !self.complete => ComponentOwner::Cut,
                    Some(at) => ComponentOwner::Component(at),
                    None => ComponentOwner::Unsettled,
                })
            }
        })
    }

    /// An error once time is up, which [`Self::run`] turns into a time cut.
    fn check(&self) -> Result<()> {
        ensure!(!(self.stopped)(), "the map ran out of time");
        Ok(())
    }

    /// Inside the selection of this read.
    fn admits(&self, path: &str) -> bool {
        self.read.accepts_path(path)
            && self.narrowed.allows_path(path)
            && split(&self.member.roots, path).is_some()
    }

    fn owner(&self) -> bool {
        self.member.audience == ReadAudience::Owner
    }

    fn file(&self, path: &str) -> Result<Option<File>> {
        let Some(compact) = self.read.artifact(path)? else {
            return Ok(None);
        };
        let Some((root, relative)) = split(&self.member.roots, path) else {
            return Ok(None);
        };
        Ok(Some(File {
            path: path.to_owned(),
            at: Location {
                index_id: self.member.index_id,
                source_root_id: root.source_root_id,
                path: relative.to_owned(),
            },
            role: test_catalog::role(path, &compact.language),
            hash: digest(&compact.content_hash)?,
            language: compact.language,
        }))
    }

    /// Take `bytes` of the batch's budget. False once it is used up, which is
    /// a cut of this lookup.
    fn take(&mut self, bytes: u64) -> bool {
        let used = self.bytes.saturating_add(bytes);
        if used > self.bounds.read_bytes {
            self.complete = false;
            return false;
        }
        self.bytes = used;
        true
    }

    /// The indexed facts and passages of a file, or nothing past the budget.
    fn artifact(&mut self, path: &str) -> Result<Option<Rc<Artifact>>> {
        if let Some(held) = self.held.get(path) {
            return Ok(Some(held.clone()));
        }
        self.check()?;
        let Some(compact) = self.read.artifact(path)? else {
            return Ok(None);
        };
        let bytes = compact
            .retained
            .map_or(0, |retained| retained.object_bytes as u64);
        if !self.take(bytes) {
            return Ok(None);
        }
        if self.held_bytes.saturating_add(bytes) > MAX_HELD_BYTES {
            self.held.clear();
            self.held_bytes = 0;
        }
        let artifact = Rc::new(self.kernel.current_artifact(self.read, path, false)?);
        self.held.insert(path.to_owned(), artifact.clone());
        self.held_bytes += bytes;
        Ok(Some(artifact))
    }

    /// Total lines of an admitted line-based file, or `None` when the file is
    /// not line-based or reading it would exceed the batch's byte budget.
    fn line_count(&mut self, path: &str) -> Result<Option<usize>> {
        self.check()?;
        let Some(compact) = self.read.artifact(path)? else {
            return Ok(None);
        };
        if !self.take(compact.bytes as u64) {
            return Ok(None);
        }
        let stopped = self.stopped.clone();
        let source = self
            .kernel
            .current_code_lines(self.read, path, 1..=1, &|| stopped())?;
        if source.lines.iter().any(|line| line.native.is_some())
            || (source.lines.is_empty() && compact.extraction_method != "utf8")
        {
            return Ok(None);
        }
        Ok(Some(source.total))
    }

    /// The indexed text of a file that is cited by its lines.
    fn source(&mut self, path: &str) -> Result<Option<String>> {
        self.check()?;
        let Some(compact) = self.read.artifact(path)? else {
            return Ok(None);
        };
        if !self.take(compact.bytes as u64) {
            return Ok(None);
        }
        let stopped = self.stopped.clone();
        let source = self
            .kernel
            .current_code_lines(self.read, path, 1..=usize::MAX, &|| stopped())?;
        let mut text = String::with_capacity(compact.bytes);
        for line in &source.lines {
            if line.native.is_some() {
                return Ok(None);
            }
            text.push_str(&line.text);
            text.push('\n');
        }
        Ok(Some(text))
    }

    /// Read one file's syntax. Nothing when it has none that can be read here,
    /// which is a cut when a limit of the syntax ended it.
    fn with_facts<R>(
        &mut self,
        file: &File,
        with: impl FnOnce(&mut Self, &SourceFacts<'_>, &str) -> Result<R>,
    ) -> Result<Option<R>> {
        if matches!(file.role, FileRole::Document) {
            return Ok(None);
        }
        let Some(text) = self.source(&file.path)? else {
            return Ok(None);
        };
        let stopped = self.stopped.clone();
        let found = change_facts::read(&file.language, &text, &|| stopped(), |facts| {
            with(self, facts, &text)
        });
        self.check()?;
        self.complete &= !matches!(found, Parsed::Cut);
        found.facts().transpose()
    }

    fn cite(
        &self,
        file: &File,
        location: DocumentLocation,
        cells: Option<String>,
    ) -> Result<EvidenceCitation> {
        EvidenceCitation::new(file.at.clone(), self.revision, file.hash, location, cells)
    }

    fn lines(&self, file: &File, start: usize, end: usize) -> Result<EvidenceCitation> {
        self.cite(file, DocumentLocation::Lines { start, end }, None)
    }

    fn guards(&self, file: &File, written: &WrittenGuards) -> Result<(Vec<Guard>, bool)> {
        let guards = written
            .guards
            .iter()
            .map(|guard| {
                Ok(Guard {
                    expression: guard.expression.clone(),
                    negated: guard.negated,
                    citation: self.lines(file, guard.start_line, guard.end_line)?,
                })
            })
            .collect::<Result<_>>()?;
        Ok((guards, written.complete))
    }

    /// One indexed definition, or a declaration when `declared`.
    fn site(
        &mut self,
        file: &File,
        (name, location): (&str, DocumentLocation),
        (start, end): (usize, usize),
        facts: Option<&SourceFacts<'_>>,
        declared: bool,
    ) -> Result<DefinitionSite> {
        let (guards, guards_complete) =
            match facts.map(|facts| facts.guards_at(simple(name), start, end)) {
                Some(Some(written)) => self.guards(file, &written)?,
                // Files that hold no conditions of their own are complete.
                _ => (
                    Vec::new(),
                    !matches!(file.role, FileRole::Source | FileRole::Test),
                ),
            };
        let (cells, all) = facts.map_or((Vec::new(), true), |facts| {
            cited_cells(&facts.comments_about(start, end))
        });
        self.complete &= all;
        Ok(DefinitionSite {
            subject: Subject {
                kind: SubjectKind::Symbol,
                at: file.at.clone(),
                location: Some(location.clone()),
                name: name.to_owned(),
            },
            phrase: None,
            file_role: file.role,
            language: file.language.clone(),
            citation: self.cite(file, location, None)?,
            guards,
            guards_complete,
            declared,
            cited_cells: cells,
        })
    }

    fn fact_site(
        &mut self,
        file: &File,
        fact: &Fact,
        facts: Option<&SourceFacts<'_>>,
    ) -> Result<DefinitionSite> {
        self.site(
            file,
            (&fact.name, fact.location.clone()),
            (fact.start_line, fact.end_line.max(fact.start_line)),
            facts,
            false,
        )
    }

    /// The definition at one place among a file's facts. Its file is not the
    /// one that is being read.
    fn other_site(
        &mut self,
        file: &File,
        artifact: &Artifact,
        at: usize,
    ) -> Result<DefinitionSite> {
        let key = (file.path.clone(), at);
        if let Some(known) = self.sites.get(&key) {
            return Ok(known.clone());
        }
        let fact = &artifact.facts[at];
        let read = self.with_facts(file, |maps, facts, _| {
            maps.fact_site(file, fact, Some(facts))
        })?;
        let site = match read {
            Some(site) => site,
            None => self.fact_site(file, fact, None)?,
        };
        // What a cut left out is worked out again for the next lookup.
        if self.complete {
            self.sites.insert(key, site.clone());
        }
        Ok(site)
    }

    /// The files of the selection, decided once for the batch.
    fn admitted(&mut self) -> Result<Rc<AdmittedFiles>> {
        if let Some(known) = &self.admitted {
            return Ok(known.clone());
        }
        let stopped = self.stopped.clone();
        let admitted = self
            .read
            .admitted_files(|path| self.admits(path), move || stopped())?;
        Ok(self.admitted.insert(Rc::new(admitted)).clone())
    }

    /// The admitted files that define `name`.
    fn named(&mut self, name: &str) -> Result<Vec<String>> {
        let admitted = self.admitted()?;
        let stopped = self.stopped.clone();
        let mut inside = Vec::new();
        let visited = self.read.visit_named(
            Lookup::FactName(name),
            &admitted,
            move || stopped(),
            |path| {
                if inside.len() == self.bounds.named_files {
                    return Ok(false);
                }
                inside.push(path.to_owned());
                Ok(true)
            },
        )?;
        self.looked_at += visited.looked_at;
        self.complete &= visited.finished;
        Ok(inside)
    }

    /// How many definitions in the authorized files that the selection leaves
    /// out have the whole written name. Only an owner is told so, and nothing
    /// else of such a file leaves this reader.
    fn places_elsewhere(&mut self, segments: &[&str], name: &str) -> Result<PlacesOutside> {
        if !self.owner() {
            return Ok(PlacesOutside::Unproven);
        }
        let admitted = self.admitted()?;
        let stopped = self.stopped.clone();
        let Some(files) = self.read.named_elsewhere(
            Lookup::FactName(name),
            &admitted,
            MAX_FILES_ELSEWHERE,
            move || stopped(),
        )?
        else {
            return Ok(PlacesOutside::Unproven);
        };
        let mut places = 0;
        for path in files {
            let Some(places_there) = self.elsewhere(&path, |artifact| {
                (definitions_of(artifact, &path, segments).iter())
                    .filter(|(_, proven)| *proven)
                    .count()
            })?
            else {
                return Ok(PlacesOutside::Unproven);
            };
            places += places_there;
        }
        Ok(PlacesOutside::of(places))
    }

    /// What the indexed facts of a file outside the selection say, or nothing
    /// past the budget. That is no cut of what the selection holds.
    fn elsewhere(
        &mut self,
        path: &str,
        says: impl FnOnce(&Artifact) -> usize,
    ) -> Result<Option<usize>> {
        let complete = self.complete;
        let artifact = self.artifact(path)?;
        self.complete = complete;
        Ok(artifact.map(|artifact| says(&artifact)))
    }

    /// The admitted passages that hold every one of `words`, by file.
    fn passages(&mut self, words: &str) -> Result<BTreeMap<String, Vec<usize>>> {
        let mut found: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        if airk_core::lexical::terms(words).is_empty() {
            return Ok(found);
        }
        let stopped = self.stopped.clone();
        let stopped = move || stopped();
        let corpus = match self.corpus.take() {
            Some(corpus) => corpus,
            None => self.read.selected_corpus(
                &mut |path, _| {
                    if self.admits(path) {
                        FileEligibility::Admitted
                    } else {
                        FileEligibility::Outside
                    }
                },
                stopped.clone(),
            )?,
        };
        let matches = self.read.selected_matches(
            &corpus,
            words,
            false,
            MatchBounds {
                matches: self.bounds.passages,
                filtered: 0,
            },
            stopped,
        )?;
        self.corpus = Some(corpus);
        self.complete &= matches.complete;
        for one in matches.matches {
            found
                .entry(one.candidate.citation.path)
                .or_default()
                .push(usize::try_from(one.candidate.local)?);
        }
        for places in found.values_mut() {
            places.sort_unstable();
        }
        Ok(found)
    }

    // Definitions.

    fn definitions(&mut self, written: &str, max: usize) -> Result<Definitions> {
        let mut found = Definitions {
            complete: true,
            ..Definitions::cut()
        };
        if names_symbol(written) {
            let segments = segments(written);
            let name = segments.last().copied().unwrap_or(written);
            let mut below = Vec::new();
            for path in self.named(name)? {
                self.defined_in(&path, &segments, &mut found.inside, &mut below)?;
            }
            if found.inside.is_empty() && !below.is_empty() {
                found.inside = below;
                found.proven = false;
            }
            if found.inside.is_empty() {
                self.declared(&segments, &mut found.inside)?;
            }
            if found.inside.is_empty() && self.complete {
                found.outside = self.places_elsewhere(&segments, name)?;
            }
        } else {
            self.passages_defining(written, &mut found.inside)?;
        }
        found.inside.sort_by_cached_key(site_key);
        // One more than any use needs already proves that there are too many.
        found.inside.truncate(max);
        found.complete = self.complete;
        Ok(found)
    }

    /// The definitions of a file that `segments` name, and those whose module
    /// only the end of the file's path agrees with.
    fn defined_in(
        &mut self,
        path: &str,
        segments: &[&str],
        found: &mut Vec<DefinitionSite>,
        below: &mut Vec<DefinitionSite>,
    ) -> Result<()> {
        let Some(artifact) = self.artifact(path)? else {
            return Ok(());
        };
        let defined = definitions_of(&artifact, path, segments);
        if defined.is_empty() {
            return Ok(());
        }
        let Some(file) = self.file(path)? else {
            return Ok(());
        };
        for (at, proven) in defined {
            let site = self.other_site(&file, &artifact, at)?;
            if proven { &mut *found } else { &mut *below }.push(site);
        }
        Ok(())
    }

    /// Fields, constants and variables that the source declares.
    fn declared(&mut self, segments: &[&str], found: &mut Vec<DefinitionSite>) -> Result<()> {
        let (name, owner) = match segments {
            [name] => (*name, None),
            [owner, name] => (*name, Some(*owner)),
            _ => return Ok(()),
        };
        let files = self.passages(&words(name).join(" "))?;
        for (read, path) in files.keys().enumerate() {
            self.check()?;
            if read == self.bounds.read_files || found.len() >= MAX_DECLARED {
                self.complete = false;
                return Ok(());
            }
            let Some(file) = self.file(path)? else {
                continue;
            };
            if !matches!(file.role, FileRole::Source | FileRole::Test) {
                continue;
            }
            let declared = self.with_facts(&file, |maps, facts, _| {
                facts
                    .declarations(name)
                    .into_iter()
                    .filter(|declared| {
                        owner.is_none_or(|owner| declared.owner.as_deref() == Some(owner))
                    })
                    .map(|declared| {
                        let (start, end) = (declared.start_line, declared.end_line);
                        maps.site(
                            &file,
                            (name, DocumentLocation::Lines { start, end }),
                            (start, end),
                            Some(facts),
                            true,
                        )
                    })
                    .collect::<Result<Vec<_>>>()
            })?;
            found.extend(declared.into_iter().flatten());
        }
        Ok(())
    }

    /// The passages that define a phrase or a requirement ID.
    fn passages_defining(&mut self, written: &str, found: &mut Vec<DefinitionSite>) -> Result<()> {
        let term = Term::of(written);
        for (path, places) in self.passages(written)? {
            self.check()?;
            let Some(file) = self.file(&path)? else {
                continue;
            };
            if file.role != FileRole::Document {
                continue;
            }
            let Some(artifact) = self.artifact(&path)? else {
                return Ok(());
            };
            for place in document_places(&artifact, &places) {
                if !term.defined_by(place.text) || !citable(&place.location) {
                    continue;
                }
                let written = written.trim().to_owned();
                let subject = Subject {
                    kind: SubjectKind::DocumentPart,
                    at: file.at.clone(),
                    location: Some(place.location.clone()),
                    name: place.sheet().unwrap_or_else(|| written.clone()),
                };
                let citation = self.cite(&file, place.location, place.cell)?;
                // Two passages can hold one place.
                if found.iter().any(|site| site.citation == citation) {
                    continue;
                }
                found.push(DefinitionSite {
                    subject,
                    phrase: Some(written),
                    file_role: file.role,
                    language: file.language.clone(),
                    citation,
                    guards: Vec::new(),
                    guards_complete: true,
                    declared: false,
                    cited_cells: Vec::new(),
                });
            }
        }
        Ok(())
    }

    // Paths.

    /// A path is read as the folder publishes it, or as one of its roots does.
    fn path(&mut self, written: &str, line: Option<usize>, max: usize) -> Result<PathMatch> {
        let written = written.replace('\\', "/");
        let written = written.trim_start_matches("./");
        if written.is_empty()
            || written
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
        {
            return Ok(PathMatch::Absent);
        }
        let mut spelled: BTreeSet<String> = BTreeSet::from([written.to_owned()]);
        for root in &self.member.roots {
            spelled.extend(own_spelling(
                &self.member.roots,
                &Location {
                    index_id: self.member.index_id,
                    source_root_id: root.source_root_id,
                    path: written.to_owned(),
                },
            ));
        }
        let (mut inside, mut outside) = (Vec::new(), 0);
        for path in spelled {
            if holds_file(self.read, Some(self.narrowed), &path)? && self.admits(&path) {
                inside.push(path);
            } else if self.owner() && holds_file(self.read, None, &path)? {
                outside += 1;
            }
        }
        let [path] = inside.as_slice() else {
            return Ok(match (inside.is_empty(), outside) {
                (false, _) => PathMatch::Copies,
                (true, 0) => PathMatch::Absent,
                (true, 1) => PathMatch::Outside,
                (true, _) => PathMatch::OutsideTwice,
            });
        };
        let (Some(file), Some(artifact)) = (self.file(path)?, self.artifact(path)?) else {
            return Ok(PathMatch::Found(Found::cut()));
        };
        let defined = match line {
            Some(line) => on_line(&artifact, line).named(),
            None => outermost(&artifact),
        };
        if defined.is_empty()
            && let Some(requested) = line
            && !file.at.path.trim().is_empty()
            && let Some(total_lines) = self.line_count(path)?
            && requested > total_lines
        {
            if file.at.path.len() > MAX_CLAIM_TEXT {
                return Ok(PathMatch::Cut);
            }
            return Ok(PathMatch::LineOutOfRange {
                path: file.at.path,
                total_lines: total_lines as u64,
            });
        }
        let mut items = Vec::new();
        for at in defined.into_iter().take(max) {
            items.push(self.other_site(&file, &artifact, at)?);
        }
        items.sort_by_cached_key(site_key);
        Ok(PathMatch::Found(Found {
            items,
            complete: self.complete,
        }))
    }

    // References.

    fn references(&mut self, target: &DefinitionSite, max: usize) -> Result<MapEvidence> {
        let written = target.phrase.as_ref().unwrap_or(&target.subject.name);
        let name = simple(written);
        let phrase = target.file_role == FileRole::Document;
        let term = Term::of(if phrase { written } else { name });
        let query = if phrase {
            written.to_owned()
        } else {
            words(name).join(" ")
        };
        let mut files: BTreeMap<String, Vec<usize>> = self.passages(&query)?;
        // Tests that look for text in the target's own file need not name it.
        let own = own_spelling(&self.member.roots, &target.citation.at)
            .filter(|_| target.citation.at.index_id == self.member.index_id && !phrase);
        let mut text_tests = BTreeSet::new();
        if let Some(own) = &own {
            let file = own.rsplit('/').next().unwrap_or(own);
            for path in self.passages(file)?.into_keys() {
                if self
                    .file(&path)?
                    .is_some_and(|file| file.role == FileRole::Test && file.language == "python")
                {
                    files.entry(path.clone()).or_default();
                    text_tests.insert(path);
                }
            }
        }
        let cited = self.cited_files(&target.cited_cells)?;
        for (_, path) in &cited {
            files.entry(path.clone()).or_default();
        }
        let mut ordered: Vec<(File, Vec<usize>)> = Vec::with_capacity(files.len());
        for (path, places) in files {
            if let Some(file) = self.file(&path)? {
                ordered.push((file, places));
            }
        }
        ordered.sort_by(|one, two| one.0.at.cmp(&two.0.at));
        let mut found: Vec<Reference> = Vec::new();
        let mut renamed_import = false;
        let mut renamed_import_in_test = false;
        let mut renamed_import_site: Option<MemberRenamedImport> = None;
        for (read, (file, places)) in ordered.iter().enumerate() {
            self.check()?;
            if read == self.bounds.read_files {
                self.complete = false;
                break;
            }
            let mut here = if file.role == FileRole::Document {
                self.document_uses(file, places, target, name, &term)?
            } else if phrase {
                self.phrase_uses(file, places, target, &term, max + 1 - found.len())?
            } else {
                let (uses, alias_site) =
                    self.code_uses(file, places, target, name, max + 1 - found.len())?;
                if let Some(site) = alias_site {
                    renamed_import = true;
                    if file.role == FileRole::Test {
                        renamed_import_in_test = true;
                    }
                    MemberRenamedImport::keep_earlier(&mut renamed_import_site, site);
                }
                uses
            };
            if let Some(own) = own.as_deref().filter(|_| text_tests.contains(&file.path)) {
                let checks = self.text_checks(file, own, target)?;
                // The text that a test looks for is not a second mention.
                here.retain(|reference| {
                    reference.kind != UseKind::Mention
                        || !checks
                            .iter()
                            .any(|check| check.site.citation == reference.site.citation)
                });
                here.extend(checks);
            }
            here.sort_by_key(|reference| line_of(&reference.site.citation.location));
            found.extend(here);
            if found.len() > max {
                found.truncate(max);
                self.complete = false;
                break;
            }
        }
        let mut cited: Vec<CitedFile> = cited
            .iter()
            .filter_map(|(file, path)| {
                let (root, relative) = split(&self.member.roots, path)?;
                Some(CitedFile {
                    file: file.clone(),
                    at: Location {
                        index_id: self.member.index_id,
                        source_root_id: root.source_root_id,
                        path: relative.to_owned(),
                    },
                })
            })
            .collect();
        cited.sort();
        Ok(MapEvidence::References {
            found: Found {
                items: found,
                complete: self.complete,
            },
            cited,
            renamed_import,
            renamed_import_in_test,
            renamed_import_site,
        })
    }

    /// Each written workbook with the admitted files that it could name, at
    /// most two for each.
    fn cited_files(&mut self, cells: &[CitedCells]) -> Result<Vec<(String, String)>> {
        let mut named: BTreeMap<&str, (&CitedCells, usize)> = BTreeMap::new();
        for cell in cells {
            named.entry(&cell.file).or_insert((cell, 0));
        }
        if named.is_empty() {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        for path in self.admitted()?.paths() {
            self.check()?;
            for (file, (cell, known)) in &mut named {
                if *known < 2 && cell.may_name(path) {
                    *known += 1;
                    found.push(((*file).to_owned(), path.to_owned()));
                }
            }
        }
        Ok(found)
    }

    /// The place that uses something, with the definition around it.
    fn line_site(
        &mut self,
        file: &File,
        artifact: &Artifact,
        line: usize,
        citation: EvidenceCitation,
        facts: Option<&SourceFacts<'_>>,
    ) -> Result<LineSite> {
        // A definition that shares the line with another one is not told apart.
        let definition = match on_line(artifact, line).around {
            Some(at) => Some(Box::new(self.fact_site(
                file,
                &artifact.facts[at],
                facts,
            )?)),
            None => None,
        };
        Ok(LineSite {
            subject: definition.as_ref().map_or_else(
                || Subject {
                    kind: SubjectKind::File,
                    at: file.at.clone(),
                    location: None,
                    name: basename(&file.at.path).to_owned(),
                },
                |definition| definition.subject.clone(),
            ),
            definition,
            file_role: file.role,
            language: file.language.clone(),
            citation,
        })
    }

    /// The first uses of a target's name in one file that is not a document, at
    /// most `room`, plus the best renamed import (or local export alias in the
    /// target's defining file) found in this file, preferring a bound import
    /// over an unproven one, then earliest line.
    fn code_uses(
        &mut self,
        file: &File,
        places: &[usize],
        target: &DefinitionSite,
        name: &str,
        room: usize,
    ) -> Result<(Vec<Reference>, Option<MemberRenamedImport>)> {
        let Some(artifact) = self.artifact(&file.path)? else {
            return Ok((Vec::new(), None));
        };
        let own = (target.citation.at == file.at)
            .then(|| line_span(&target.citation.location))
            .flatten();
        let read = self.with_facts(file, |maps, facts, _| {
            let mut found = Vec::new();
            let mut failed = Ok(());
            facts.uses(name, &mut |used| {
                let used = maps.code_use(file, &artifact, facts, used, (target, own));
                step(used, &mut found, room, &mut failed)
            });
            failed?;
            let mut best_alias: Option<MemberRenamedImport> = None;
            for aliased in facts.renamed_imports(name) {
                maps.check()?;
                let synthetic = WrittenUse {
                    line: aliased.line,
                    kind: UseKind::Import,
                    written: aliased.original,
                    tie: aliased.tie,
                    field: None,
                    guards: WrittenGuards::default(),
                };
                let matched_bound =
                    match maps.bind(file, &artifact, facts, &synthetic, Some(target))? {
                        Binding::Bound(bound) if bound.as_ref() == target => Some(true),
                        Binding::Unproven => Some(false),
                        _ => None,
                    };
                if let Some(bound) = matched_bound {
                    MemberRenamedImport::keep_earlier(
                        &mut best_alias,
                        MemberRenamedImport {
                            bound,
                            at: file.at.clone(),
                            line: aliased.line as u64,
                        },
                    );
                }
            }
            // A script also takes a name from a module that it loads with
            // `require()`, and nothing follows the name through that call. The
            // first call that loads the target's own file is told like an
            // import that may name the target: the map is partial and names
            // the line.
            for (line, written) in facts.requires() {
                maps.check()?;
                if maps.requires_file_of(file, &written, target)? {
                    MemberRenamedImport::keep_earlier(
                        &mut best_alias,
                        MemberRenamedImport {
                            bound: false,
                            at: file.at.clone(),
                            line: line as u64,
                        },
                    );
                    break;
                }
            }
            // A scan ends early when the time is up.
            maps.check()?;
            Ok((found, best_alias))
        })?;
        match read {
            Some(found) => Ok(found),
            // Text without a grammar only mentions the name.
            None => Ok((
                self.plain_uses(file, &artifact, places, target, &|line| {
                    identifiers(line).any(|word| word == name)
                })?,
                None,
            )),
        }
    }

    /// Whether `file` loads the file that defines `target` with a `require()`
    /// of the module `written`. Only a file that the selection admits is
    /// found, so the answer says nothing about a file outside it.
    fn requires_file_of(
        &mut self,
        file: &File,
        written: &str,
        target: &DefinitionSite,
    ) -> Result<bool> {
        if file.at == target.citation.at {
            return Ok(false);
        }
        let selected = &mut Reach {
            maps: self,
            whole: false,
            test: file.role == FileRole::Test,
        };
        let origin = Origin::Script(written.to_owned());
        let Module::File { path, .. } = modules::resolve(&file.path, &origin, selected)? else {
            return Ok(false);
        };
        Ok(self
            .file(&path)?
            .is_some_and(|loaded| loaded.at == target.citation.at))
    }

    /// One use, unless it lies in the target itself.
    fn code_use(
        &mut self,
        file: &File,
        artifact: &Artifact,
        facts: &SourceFacts<'_>,
        used: WrittenUse,
        (target, own): (&DefinitionSite, Option<(usize, usize)>),
    ) -> Result<Option<Reference>> {
        self.check()?;
        let binding = self.bind(file, artifact, facts, &used, Some(target))?;
        let within = own.is_some_and(|(start, end)| (start..=end).contains(&used.line));
        let writes_itself = used.kind == UseKind::Assignment
            && matches!(&binding, Binding::Bound(bound) if bound.subject == target.subject);
        if within && !writes_itself {
            // Of two definitions on one line, a line does not say which one
            // holds the use.
            self.complete &= target.declared || on_line(artifact, used.line).shared.is_empty();
            return Ok(None);
        }
        self.reference(file, artifact, facts, used, binding)
            .map(Some)
    }

    fn reference(
        &mut self,
        file: &File,
        artifact: &Artifact,
        facts: &SourceFacts<'_>,
        used: WrittenUse,
        binding: Binding,
    ) -> Result<Reference> {
        let citation = self.lines(file, used.line, used.line)?;
        let (guards, guards_complete) = self.guards(file, &used.guards)?;
        Ok(Reference {
            site: self.line_site(file, artifact, used.line, citation, Some(facts))?,
            kind: used.kind,
            written: used.written,
            binding,
            link: None,
            field: used.field,
            guards,
            guards_complete,
        })
    }

    /// Lines of a file without a grammar, or of its passages, that mention the
    /// target.
    fn plain_uses(
        &mut self,
        file: &File,
        artifact: &Artifact,
        places: &[usize],
        target: &DefinitionSite,
        holds: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<Reference>> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        for chunk in places
            .iter()
            .filter_map(|place| artifact.chunks.get(*place))
        {
            for (offset, text) in chunk.text.lines().enumerate() {
                let line = chunk.start_line + offset;
                if !holds(text) || !seen.insert(line) {
                    continue;
                }
                let location = match &chunk.location {
                    DocumentLocation::Lines { .. } => DocumentLocation::Lines {
                        start: line,
                        end: line,
                    },
                    native => native.clone(),
                };
                if !citable(&location)
                    || (&target.citation.at, &target.citation.location) == (&file.at, &location)
                {
                    continue;
                }
                let citation = self.cite(file, location, None)?;
                found.push(Reference {
                    site: self.line_site(file, artifact, line, citation, None)?,
                    kind: UseKind::Mention,
                    written: named(target).to_owned(),
                    binding: Binding::Unproven,
                    link: None,
                    field: None,
                    guards: Vec::new(),
                    guards_complete: !matches!(file.role, FileRole::Source | FileRole::Test),
                });
            }
        }
        Ok(found)
    }

    /// Where code or configuration names a phrase or a requirement ID.
    fn phrase_uses(
        &mut self,
        file: &File,
        places: &[usize],
        target: &DefinitionSite,
        term: &Term,
        room: usize,
    ) -> Result<Vec<Reference>> {
        let Some(artifact) = self.artifact(&file.path)? else {
            return Ok(Vec::new());
        };
        let read = self.with_facts(file, |maps, facts, _| {
            let mut found = Vec::new();
            let mut failed = Ok(());
            facts.texts(&|line| term.occurs(line), &mut |line, guards| {
                let used = WrittenUse {
                    line,
                    kind: UseKind::Mention,
                    written: named(target).to_owned(),
                    tie: Tie::Open,
                    field: None,
                    guards,
                };
                let used = maps.reference(file, &artifact, facts, used, Binding::Unproven);
                step(used.map(Some), &mut found, room, &mut failed)
            });
            failed?;
            maps.check()?;
            Ok(found)
        })?;
        match read {
            Some(found) => Ok(found),
            None => self.plain_uses(file, &artifact, places, target, &|line| term.occurs(line)),
        }
    }

    /// Where a document defines or mentions the target's name.
    fn document_uses(
        &mut self,
        file: &File,
        places: &[usize],
        target: &DefinitionSite,
        name: &str,
        term: &Term,
    ) -> Result<Vec<Reference>> {
        let Some(artifact) = self.artifact(&file.path)? else {
            return Ok(Vec::new());
        };
        let cited: Vec<&CitedCells> = target
            .cited_cells
            .iter()
            .filter(|cell| cell.may_name(&file.path))
            .collect();
        let mut wanted: Vec<usize> = places.to_vec();
        if !cited.is_empty() {
            // The row of a cited cell, whether or not it holds the name.
            wanted.extend(
                artifact
                    .chunks
                    .iter()
                    .enumerate()
                    .filter_map(|(at, chunk)| {
                        cited
                            .iter()
                            .any(|cell| in_row(&chunk.location, cell))
                            .then_some(at)
                    }),
            );
            wanted.sort_unstable();
            wanted.dedup();
        }
        let mut found: Vec<Reference> = Vec::new();
        for place in document_places(&artifact, &wanted) {
            self.check()?;
            let defines = term.defined_by(place.text);
            if !(defines || term.occurs(place.text)) || !citable(&place.location) {
                continue;
            }
            let own = (
                &target.citation.at,
                &target.citation.location,
                &target.citation.cells,
            ) == (&file.at, &place.location, &place.cell);
            if own {
                continue;
            }
            let tie = cited.iter().find(|cell| {
                defines
                    && in_row(&place.location, cell)
                    && place.cell.as_deref() == Some(&cell.cell)
            });
            let subject = place.sheet().map_or_else(
                || Subject {
                    kind: SubjectKind::File,
                    at: file.at.clone(),
                    location: None,
                    name: basename(&file.at.path).to_owned(),
                },
                |name| Subject {
                    kind: SubjectKind::DocumentPart,
                    at: file.at.clone(),
                    location: Some(place.location.clone()),
                    name,
                },
            );
            let reference = Reference {
                site: LineSite {
                    subject,
                    definition: None,
                    file_role: file.role,
                    language: file.language.clone(),
                    citation: self.cite(file, place.location, place.cell)?,
                },
                kind: if defines {
                    UseKind::DocumentDefinition
                } else {
                    UseKind::Mention
                },
                written: name.to_owned(),
                binding: tie.map_or(Binding::Unproven, |cell| Binding::CitedCells {
                    file: cell.file.clone(),
                }),
                link: tie.map(|cell| commented(target, cell)).transpose()?,
                field: None,
                guards: Vec::new(),
                guards_complete: true,
            };
            if !found.contains(&reference) {
                found.push(reference);
            }
        }
        Ok(found)
    }

    /// Assertions of a test that literal text of the target occurs in the
    /// target's own file, which the test opens by its path.
    fn text_checks(
        &mut self,
        file: &File,
        own: &str,
        target: &DefinitionSite,
    ) -> Result<Vec<Reference>> {
        let Some((start, end)) = line_span(&target.citation.location) else {
            return Ok(Vec::new());
        };
        let (Some(artifact), Some(source)) = (self.artifact(&file.path)?, self.source(own)?) else {
            return Ok(Vec::new());
        };
        let defined: Vec<&str> = source
            .lines()
            .skip(start - 1)
            .take(end + 1 - start)
            .collect();
        let found = self.with_facts(file, |maps, facts, _| {
            let mut found = Vec::new();
            for check in facts.text_assertions() {
                if !defined.iter().any(|line| line.contains(&check.literal))
                    || maps.opened(&file.path, check.above, &check.file).as_deref() != Some(own)
                {
                    continue;
                }
                let used = WrittenUse {
                    line: check.line,
                    kind: UseKind::Assertion,
                    written: check.literal,
                    tie: Tie::Open,
                    field: None,
                    guards: check.guards,
                };
                let binding = Binding::Bound(Box::new(target.clone()));
                found.push(maps.reference(file, &artifact, facts, used, binding)?);
            }
            Ok(found)
        })?;
        Ok(found.unwrap_or_default())
    }

    /// The published path that a test opens: `file` below the directory that
    /// lies `above` steps over the test's own one, inside the test's root.
    fn opened(&self, test: &str, above: usize, file: &str) -> Option<String> {
        let (_, relative) = split(&self.member.roots, test)?;
        let root = &test[..test.len() - relative.len()];
        let mut directory = relative.rsplit_once('/').map_or("", |(at, _)| at);
        for _ in 0..above {
            if directory.is_empty() {
                return None;
            }
            directory = directory.rsplit_once('/').map_or("", |(at, _)| at);
        }
        Some(if directory.is_empty() {
            format!("{root}{file}")
        } else {
            format!("{root}{directory}/{file}")
        })
    }

    // Bindings.

    /// What the file ties a use to, as a binding.
    fn bind(
        &mut self,
        file: &File,
        artifact: &Artifact,
        facts: &SourceFacts<'_>,
        used: &WrittenUse,
        target: Option<&DefinitionSite>,
    ) -> Result<Binding> {
        let name = simple(&used.written);
        let (origin, name) = match &used.tie {
            Tie::Elsewhere => return Ok(Binding::Elsewhere),
            Tie::Member => return Ok(Binding::Member),
            Tie::Open => return Ok(Binding::Unproven),
            Tie::Here(line) => {
                if let Some(target) = target
                    && target.citation.at == file.at
                    && simple(&target.subject.name) == name
                    && line_span(&target.citation.location).is_some_and(|(start, _)| start == *line)
                {
                    return Ok(Binding::Bound(Box::new(target.clone())));
                }
                let facts_of: Vec<&Fact> = definitions(artifact)
                    .map(|at| &artifact.facts[at])
                    .filter(|fact| fact.start_line == *line && fact.name == name)
                    .collect();
                return Ok(match facts_of.as_slice() {
                    [fact] => Binding::Bound(Box::new(self.fact_site(file, fact, Some(facts))?)),
                    // A variable or a field that the index does not define.
                    [] => Binding::Elsewhere,
                    _ => Binding::Unproven,
                });
            }
            Tie::Module { origin, name } => (origin, name),
        };
        self.bind_module(file, origin, name, target)
    }

    /// Resolve a module origin and imported name inside `file` to its positive
    /// binding (shared by ordinary imports and renamed-import detection).
    fn bind_module(
        &mut self,
        file: &File,
        origin: &Origin,
        name: &str,
        target: Option<&DefinitionSite>,
    ) -> Result<Binding> {
        let selected = &mut Reach {
            maps: self,
            whole: false,
            test: file.role == FileRole::Test,
        };
        let (path, within) = match modules::resolve(&file.path, origin, selected)? {
            Module::File { path, within } => (path, within),
            Module::Library => return Ok(Binding::Elsewhere),
            Module::Unknown => return self.beyond(file, origin, name),
        };
        if name.is_empty() {
            // The module itself.
            return Ok(Binding::Elsewhere);
        }
        if matches!(origin, Origin::Script(_))
            && !self.says(&path, name, false, |facts| facts.exports(name))?
        {
            return Ok(Binding::Unproven);
        }
        let (Some(other), Some(defined)) = (self.file(&path)?, self.artifact(&path)?) else {
            return Ok(Binding::Unproven);
        };
        let facts_of = top_level(&defined, name, &within);
        Ok(match facts_of.as_slice() {
            [at] => {
                let fact = &defined.facts[*at];
                let known = target.filter(|target| {
                    target.citation.at == other.at
                        && target.citation.location == fact.location
                        && target.subject.name == fact.name
                });
                Binding::Bound(Box::new(match known {
                    Some(target) => target.clone(),
                    None => self.other_site(&other, &defined, *at)?,
                }))
            }
            [] => {
                // A constant or a variable at the top level of the module.
                let declared = target.filter(|target| {
                    target.declared
                        && within.is_empty()
                        && target.citation.at == other.at
                        && target.subject.name == *name
                        && line_span(&target.citation.location).is_some_and(|(start, _)| {
                            let there = on_line(&defined, start);
                            there.around.is_none() && there.shared.is_empty()
                        })
                });
                declared.map_or(Binding::Unproven, |target| {
                    Binding::Bound(Box::new(target.clone()))
                })
            }
            _ => Binding::Unproven,
        })
    }

    /// A name from a file that the selection does not hold. An owner learns
    /// that the import names the one definition there, or the file itself.
    fn beyond(&mut self, file: &File, origin: &Origin, name: &str) -> Result<Binding> {
        if !self.owner() {
            return Ok(Binding::Unproven);
        }
        let whole = &mut Reach {
            maps: self,
            whole: true,
            test: file.role == FileRole::Test,
        };
        let module = modules::resolve(&file.path, origin, whole)?;
        let Module::File { path, within } = module else {
            return Ok(Binding::Unproven);
        };
        if !within.is_empty() || self.admits(&path) {
            return Ok(Binding::Unproven);
        }
        // A script exports a definition by its own name or by another one, and
        // the facts do not say which.
        let there = name.is_empty()
            || !matches!(origin, Origin::Script(_))
                && self.elsewhere(&path, |artifact| top_level(artifact, name, &[]).len())?
                    == Some(1);
        Ok(if there {
            Binding::Outside
        } else {
            Binding::Unproven
        })
    }

    /// What an admitted file says about a name, read once.
    fn says(
        &mut self,
        path: &str,
        name: &str,
        test: bool,
        says: impl FnOnce(&SourceFacts<'_>) -> bool,
    ) -> Result<bool> {
        let key = (path.to_owned(), name.to_owned(), test);
        if let Some(known) = self.says.get(&key) {
            return Ok(*known);
        }
        let Some(file) = self.file(path)? else {
            return Ok(false);
        };
        let said = self.with_facts(&file, |_, facts, _| Ok(says(facts)))?;
        if let Some(said) = said {
            self.says.insert(key, said);
        }
        Ok(said.unwrap_or(false))
    }

    // Calls and components.

    fn calls(&mut self, definition: &DefinitionSite, max: usize) -> Result<Found<Reference>> {
        let path = own_spelling(&self.member.roots, &definition.citation.at)
            .filter(|path| self.admits(path))
            .ok_or(EvidenceRefused::LocationNotFound)?;
        let Some((start, end)) = line_span(&definition.citation.location) else {
            return Ok(Found {
                items: Vec::new(),
                complete: true,
            });
        };
        let (Some(file), Some(artifact)) = (self.file(&path)?, self.artifact(&path)?) else {
            return Ok(Found::cut());
        };
        // The calls on a line that two definitions share belong to neither.
        if !definition.declared
            && [start, end]
                .iter()
                .any(|line| !on_line(&artifact, *line).shared.is_empty())
        {
            self.complete = false;
            return Ok(Found::cut());
        }
        let found = self.with_facts(&file, |maps, facts, _| {
            let mut found = Vec::new();
            let mut failed = Ok(());
            facts.calls(start, end, &mut |used| {
                if found.len() == max {
                    maps.complete = false;
                    return ControlFlow::Break(());
                }
                let call = maps.check().and_then(|()| {
                    let binding = maps.bind(&file, &artifact, facts, &used, None)?;
                    maps.reference(&file, &artifact, facts, used, binding)
                });
                step(call.map(Some), &mut found, usize::MAX, &mut failed)
            });
            failed?;
            maps.check()?;
            Ok(found)
        })?;
        let reads_calls = found.is_some() && finds_every_call(&file.language);
        self.complete &= reads_calls || !matches!(file.role, FileRole::Source | FileRole::Test);
        Ok(Found {
            items: found.unwrap_or_default(),
            complete: self.complete,
        })
    }

    /// The directory of the nearest manifest that names a component. A manifest
    /// that the selection leaves out, or one that cannot be read in full,
    /// settles nothing.
    fn component(&mut self, at: &Location) -> Result<Option<Location>> {
        const MANIFESTS: [&str; 5] = [
            "Cargo.toml",
            "package.json",
            "pyproject.toml",
            "go.mod",
            "composer.json",
        ];
        let Some(path) = own_spelling(&self.member.roots, at).filter(|path| self.admits(path))
        else {
            return Ok(None);
        };
        // The project files of .NET have any name.
        let dotnet = [".cs", ".fs", ".vb"].iter().any(|end| path.ends_with(end));
        if dotnet {
            return Ok(None);
        }
        let mut directory = at.path.as_str();
        while !directory.is_empty() {
            directory = directory.rsplit_once('/').map_or("", |(above, _)| above);
            let here = Location {
                index_id: at.index_id,
                source_root_id: at.source_root_id,
                path: directory.to_owned(),
            };
            let mut named = false;
            for manifest in MANIFESTS {
                self.check()?;
                let place = Location {
                    path: if directory.is_empty() {
                        manifest.to_owned()
                    } else {
                        format!("{directory}/{manifest}")
                    },
                    ..here.clone()
                };
                let Some(path) = own_spelling(&self.member.roots, &place) else {
                    return Ok(None);
                };
                if !self.admits(&path) {
                    return Ok(None);
                }
                if self.read.artifact(&path)?.is_none() {
                    continue;
                }
                let Some(text) = self.source(&path)? else {
                    return Ok(None);
                };
                let Ok(Some(signals)) = airk_ingest::project_signals(&place.path, &text) else {
                    return Ok(None);
                };
                let names = signals.signals.iter().any(|signal| {
                    signal.kind == airk_ingest::SignalKind::Package && signal.condition.is_none()
                });
                if !names && !signals.complete {
                    return Ok(None);
                }
                named |= names;
            }
            if named {
                return Ok(Some(here));
            }
        }
        Ok(None)
    }
}

/// The files that module resolution sees: those of the selection, or with
/// `whole` every authorized one, of which only the selected ones are read.
struct Reach<'m, 'a> {
    maps: &'m mut Maps<'a>,
    whole: bool,
    /// The asking file is a test, by its role.
    test: bool,
}

impl modules::Files for Reach<'_, '_> {
    fn holds(&mut self, path: &str) -> Result<bool> {
        self.maps.check()?;
        if self.whole {
            return holds_file(self.maps.read, None, path);
        }
        Ok(self.maps.admits(path) && holds_file(self.maps.read, None, path)?)
    }

    fn declares(&mut self, path: &str, name: &str, below: bool) -> Result<Option<bool>> {
        if !self.maps.admits(path) {
            return Ok(None);
        }
        let test = below && self.test;
        self.maps
            .says(path, name, test, |facts| facts.declares_module(name, test))
            .map(Some)
    }
}

/// Take one item of a scan, which ends at `room` items or at an error.
fn step(
    item: Result<Option<Reference>>,
    found: &mut Vec<Reference>,
    room: usize,
    failed: &mut Result<()>,
) -> ControlFlow<()> {
    match item {
        Ok(item) => found.extend(item),
        Err(error) => {
            *failed = Err(error);
            return ControlFlow::Break(());
        }
    }
    if found.len() >= room {
        return ControlFlow::Break(());
    }
    ControlFlow::Continue(())
}

/// The comment of the target's file that names a cell.
fn commented(target: &DefinitionSite, cell: &CitedCells) -> Result<EvidenceCitation> {
    let citation = &target.citation;
    EvidenceCitation::new(
        citation.at.clone(),
        citation.revision,
        citation.content_hash,
        DocumentLocation::Lines {
            start: cell.start_line,
            end: cell.end_line,
        },
        None,
    )
}

/// What the text that means a target says.
fn named(target: &DefinitionSite) -> &str {
    target.phrase.as_ref().unwrap_or(&target.subject.name)
}

/// What a question that was not answered says.
fn cut_answer(lookup: &MapLookup) -> MapEvidence {
    match lookup {
        MapLookup::Definitions { .. } => MapEvidence::Definitions(Definitions::cut()),
        MapLookup::Path { .. } => MapEvidence::Path(PathMatch::Cut),
        MapLookup::References { .. } => MapEvidence::References {
            found: Found::cut(),
            cited: Vec::new(),
            renamed_import: false,
            renamed_import_in_test: false,
            renamed_import_site: None,
        },
        MapLookup::Calls { .. } => MapEvidence::Calls(Found::cut()),
        MapLookup::Component { .. } => MapEvidence::Component(ComponentOwner::Cut),
    }
}

/// Keep the first half of an answer's items. False when there are none left.
fn shorten(answer: &mut MapEvidence) -> bool {
    fn half<T>(items: &mut Vec<T>, complete: &mut bool) -> bool {
        *complete = false;
        let any = !items.is_empty();
        items.truncate(items.len() / 2);
        any
    }
    match answer {
        MapEvidence::Definitions(found) => half(&mut found.inside, &mut found.complete),
        MapEvidence::Path(PathMatch::Found(found)) => half(&mut found.items, &mut found.complete),
        MapEvidence::References { found, .. } | MapEvidence::Calls(found) => {
            half(&mut found.items, &mut found.complete)
        }
        MapEvidence::Path(_) | MapEvidence::Component(_) => false,
    }
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn segments(written: &str) -> Vec<&str> {
    written
        .split(['.', ':'])
        .filter(|part| !part.is_empty())
        .collect()
}

/// The last segment of a name.
fn simple(written: &str) -> &str {
    segments(written).last().copied().unwrap_or(written)
}

/// The names of the modules that a path stands for, such as `app`, `money`.
fn module_names(path: &str) -> Vec<&str> {
    let stem = path.rsplit_once('.').map_or(path, |(stem, _)| stem);
    let mut parts: Vec<&str> = stem.split('/').collect();
    if matches!(
        parts.last(),
        Some(&("mod" | "lib" | "main" | "index" | "__init__"))
    ) {
        parts.pop();
    }
    parts
}

/// The places of a file's definitions among its facts. One that the index holds
/// twice counts once.
fn definitions(artifact: &Artifact) -> impl Iterator<Item = usize> + '_ {
    let mut seen = BTreeSet::new();
    artifact
        .facts
        .iter()
        .enumerate()
        .filter(move |(_, fact)| {
            let span = fact.code.as_ref().and_then(|code| code.span.as_ref());
            fact.kind == "definition"
                && citable(&fact.location)
                && span.is_none_or(|span| {
                    seen.insert((span.start_byte, span.end_byte, fact.name.as_str()))
                })
        })
        .map(|(at, _)| at)
}

/// The definitions of `name` that lie directly in the scope `within`.
fn top_level(artifact: &Artifact, name: &str, within: &[String]) -> Vec<usize> {
    definitions(artifact)
        .filter(|at| {
            let fact = &artifact.facts[*at];
            fact.name == name
                && fact.syntax_kind != "impl_item"
                && fact.code.as_ref().is_some_and(|code| code.scope == within)
        })
        .collect()
}

/// The indexed definitions of a file whose qualified name ends with
/// `segments`, and true. A name whose first segments are only the end of the
/// file's path comes with false: a path is not a module.
fn definitions_of(artifact: &Artifact, path: &str, segments: &[&str]) -> Vec<(usize, bool)> {
    definitions(artifact)
        .filter_map(|at| {
            let fact = &artifact.facts[at];
            // A block of methods is not the type it belongs to.
            if fact.syntax_kind == "impl_item" {
                return None;
            }
            let qualified = fact
                .code
                .as_ref()
                .map_or(fact.name.as_str(), |code| code.qualified_name.as_str());
            let own = segments_of(qualified, &fact.name);
            if own.len() >= segments.len() {
                return own.ends_with(segments).then_some((at, true));
            }
            let (modules, name) = segments.split_at(segments.len() - own.len());
            let modules: Vec<&str> = modules
                .iter()
                .copied()
                .filter(|part| !matches!(*part, "crate" | "self" | "super"))
                .collect();
            (own == name && module_names(path).ends_with(&modules)).then_some((at, false))
        })
        .collect()
}

fn segments_of<'a>(qualified: &'a str, name: &'a str) -> Vec<&'a str> {
    let own = segments(qualified);
    if own.last() == Some(&name) {
        own
    } else {
        segments(name)
    }
}

/// Definitions that lie in no other one, in file order.
fn outermost(artifact: &Artifact) -> Vec<usize> {
    let mut defined: Vec<usize> = definitions(artifact).collect();
    // One that encloses another starts no later and ends no earlier.
    defined.sort_by_key(|at| {
        let fact = &artifact.facts[*at];
        (fact.start_line, std::cmp::Reverse(fact.end_line), *at)
    });
    let mut outer: Vec<usize> = Vec::new();
    for at in defined {
        let within = |outer: &usize| encloses(&artifact.facts[*outer], &artifact.facts[at]);
        if !outer.iter().rev().take(ON_ONE_LINE).any(within) {
            outer.push(at);
        }
    }
    outer
}

/// Definitions of one line that are compared with each other.
const ON_ONE_LINE: usize = 64;

/// The definitions that hold one line.
struct OnLine {
    /// The innermost one that holds the whole of what the line shows.
    around: Option<usize>,
    /// Several that lie side by side on the line, inside `around`.
    shared: Vec<usize>,
}

impl OnLine {
    fn named(self) -> Vec<usize> {
        if self.shared.is_empty() {
            self.around.into_iter().collect()
        } else {
            self.shared
        }
    }
}

fn on_line(artifact: &Artifact, line: usize) -> OnLine {
    let mut left: Vec<usize> = definitions(artifact)
        .filter(|at| {
            let fact = &artifact.facts[*at];
            fact.start_line <= line && line <= fact.end_line.max(fact.start_line)
        })
        .collect();
    let mut found = OnLine {
        around: None,
        shared: Vec::new(),
    };
    while !left.is_empty() {
        let top = |at: &usize| {
            !left
                .iter()
                .any(|other| other != at && encloses(&artifact.facts[*other], &artifact.facts[*at]))
        };
        let tops: Vec<usize> = left.iter().copied().filter(|at| top(at)).collect();
        let [one] = tops.as_slice() else {
            found.shared = tops;
            break;
        };
        found.around = Some(*one);
        left.retain(|at| at != one);
    }
    found
}

fn line_span(location: &DocumentLocation) -> Option<(usize, usize)> {
    match location {
        DocumentLocation::Lines { start, end } => Some((*start, *end)),
        _ => None,
    }
}

fn line_of(location: &DocumentLocation) -> usize {
    match location {
        DocumentLocation::Lines { start, .. } => *start,
        DocumentLocation::Block { number } | DocumentLocation::Slide { number } => *number,
        DocumentLocation::TableRow { row, .. } | DocumentLocation::WorksheetRow { row, .. } => *row,
        DocumentLocation::Mapped { .. } => 0,
    }
}

type SiteKey = (SourceRootId, String, usize, usize);

fn site_key(site: &DefinitionSite) -> SiteKey {
    let at = &site.citation.at;
    let (start, end) =
        line_span(&site.citation.location).unwrap_or_else(|| (line_of(&site.citation.location), 0));
    (at.source_root_id, at.path.clone(), start, end)
}

fn in_row(location: &DocumentLocation, cited: &CitedCells) -> bool {
    matches!(location, DocumentLocation::WorksheetRow { sheet, row }
        if *sheet == cited.sheet
            && cited.cell.trim_start_matches(|c: char| c.is_ascii_alphabetic()).parse() == Ok(*row))
}

/// One line, one cell or one passage of a document.
struct Place<'a> {
    text: &'a str,
    location: DocumentLocation,
    cell: Option<String>,
}

impl Place<'_> {
    /// `Payouts!D18`, for a cell of a worksheet.
    fn sheet(&self) -> Option<String> {
        let DocumentLocation::WorksheetRow { sheet, row } = &self.location else {
            return None;
        };
        Some(match &self.cell {
            Some(cell) => format!("{sheet}!{cell}"),
            None => format!("{sheet}, row {row}"),
        })
    }
}

/// The smallest places of these passages that can be cited exactly.
fn document_places<'a>(artifact: &'a Artifact, passages: &[usize]) -> Vec<Place<'a>> {
    let mut places = Vec::new();
    for chunk in passages.iter().filter_map(|at| artifact.chunks.get(*at)) {
        let cells = matches!(chunk.location, DocumentLocation::WorksheetRow { .. })
            .then(|| {
                artifact
                    .facts
                    .iter()
                    .filter(|fact| fact.location == chunk.location)
                    .find_map(|fact| fact.document.as_ref()?.table.as_ref())
            })
            .flatten();
        if let Some(table) = cells {
            places.extend(table.cells.iter().map(|cell| Place {
                text: &cell.value,
                location: chunk.location.clone(),
                cell: cell.address.clone(),
            }));
            continue;
        }
        places.extend(chunk.text.lines().enumerate().map(|(offset, text)| {
            let line = chunk.start_line + offset;
            Place {
                text,
                location: match &chunk.location {
                    DocumentLocation::Lines { .. } => DocumentLocation::Lines {
                        start: line,
                        end: line,
                    },
                    native => native.clone(),
                },
                cell: None,
            }
        }));
    }
    places
}

#[cfg(test)]
mod tests;

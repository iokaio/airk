// SPDX-License-Identifier: Apache-2.0
//! The rules: admitted files and written manifest signals in, claims out.
//! Every value a claim carries is AIRK's own vocabulary, a checked name,
//! version or path, an identifier pattern or a catalog template. No sentence
//! from a file becomes a claim, and a claim is made only from positive, cited
//! evidence inside the selection; anything less is a gap or a lower bound.
use super::{
    evidence::{
        Cut, IndexedFile, Interrupted, ProfileEvidence, SavedText, TextLimits, interrupted,
    },
    member::ProfileMember,
    rules::{self, RuleSupport},
};
use airk_core::{
    DocumentLocation,
    agent_assist::{FileRole, test_catalog},
    evidence_report::EvidenceCitation,
    identity::RevisionToken,
    location_selection::Location,
    project_profile::{
        Claim, ClaimBasis, ClaimGap, MAX_CLAIM_TEXT, ProfileFocus, ProfileWork, Property, Relation,
        RelationTarget, Statement, Subject, SubjectKind,
    },
};
use airk_ingest::{
    DependencyScope, ProjectSignal, SignalKind, conjunction, is_solution, project_signals,
};
use anyhow::Result;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

/// Bytes of one saved file a rule reads, and of one lockfile.
const MAX_TEXT: usize = 1 << 20;
const MAX_LOCK: usize = 4 << 20;
/// The stored object that holds a text may be this many times its bound.
const OBJECT_FACTOR: usize = 8;
const MAX_MANIFESTS: usize = 2_048;
const MAX_LANGUAGE_READS: usize = 128;
/// Files tried for one language of one owner before its basis is unknown, and
/// test files tried for one test project before nothing is claimed.
const TRIES: usize = 4;
const MAX_TEST_PROJECTS: usize = 2_048;
const MAX_TEST_READS: usize = 128;
const TEST_FILES_PER_OWNER: usize = 8;
const MAX_ENTRY_READS: usize = 64;
const ENTRIES_PER_OWNER: usize = 3;
const MAX_GUIDANCE: usize = 128;
const MAX_DOCUMENTS: usize = 256;
const MAX_REQUIREMENTS: usize = 4_096;
const STATUS_LINES: usize = 40;
/// Lines of one document between two looks at the deadline.
const LINES_PER_CHECK: usize = 256;

/// Dependency, build-output and generated folders. No rule reads below them.
const SKIPPED: &[&str] = &[
    "node_modules",
    "vendor",
    "third_party",
    "target",
    "obj",
    "dist",
    ".git",
    "__pycache__",
    ".venv",
    "generated",
];
/// Folders whose code describes no production stack and ranks last.
const FIXTURES: &[&str] = &["fixtures", "testdata", "examples", "samples"];
/// Office documents whose text the document read opens.
const OFFICE: &[&str] = &["docx", "xlsx", "pptx", "odt", "ods", "odp"];
const STATUSES: &[&str] = &[
    "proposed",
    "draft",
    "accepted",
    "superseded",
    "deprecated",
    "rejected",
];

pub(super) const ALL: [ProfileFocus; 9] = [
    ProfileFocus::Locations,
    ProfileFocus::Stack,
    ProfileFocus::Components,
    ProfileFocus::Interfaces,
    ProfileFocus::Dependencies,
    ProfileFocus::Deployment,
    ProfileFocus::Tests,
    ProfileFocus::Guidance,
    ProfileFocus::Requirements,
];
/// The sections a manifest feeds.
const MANIFEST_SECTIONS: [ProfileFocus; 4] = [
    ProfileFocus::Components,
    ProfileFocus::Stack,
    ProfileFocus::Dependencies,
    ProfileFocus::Tests,
];

/// The package ecosystem a manifest belongs to. Names resolve only within one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Ecosystem {
    Cargo,
    Npm,
    Python,
    Composer,
    Go,
    Dotnet,
    /// A Visual Studio solution. It lists projects and owns no file but its own.
    Solution,
}

#[derive(Clone, Debug)]
pub(super) struct Component {
    pub(super) ecosystem: Ecosystem,
    /// At the manifest's directory, or at the manifest itself when only the
    /// manifest is inside the selection.
    pub(super) subject: Subject,
    /// The manifest's directory, for ownership. It is never emitted.
    pub(super) dir: Location,
    pub(super) manifest: Location,
    /// The line that declares the component's name.
    pub(super) declared: EvidenceCitation,
    /// Source files it owns, outside fixture folders.
    pub(super) weight: u64,
    pub(super) fixture: bool,
}

/// What a claim describes: a component, or a folder anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Owner {
    Component(usize),
    Folder(usize),
}

#[derive(Clone, Debug)]
pub(super) struct Found {
    pub(super) owner: Owner,
    /// Other owners the claim is evidence for, such as the components whose
    /// declarations a workspace lock entry answers.
    pub(super) related: Vec<Owner>,
    pub(super) claim: Claim,
}

/// A workspace manifest and the components its patterns prove are members,
/// less those it excludes.
struct Workspace {
    ecosystem: Ecosystem,
    dir: Location,
    manifest: Location,
    /// Exclusions, resolved within the root.
    excludes: Vec<String>,
    members: Vec<usize>,
}

impl Workspace {
    fn excludes(&self, dir: &str) -> bool {
        self.excludes
            .iter()
            .any(|exclude| within(exclude, dir) || glob(exclude, dir))
    }
}

/// What the rules found in one member.
#[derive(Default)]
pub(super) struct Scan {
    pub(super) components: Vec<Component>,
    /// Admitted files that no component owns, grouped at the shallowest
    /// admitted directory above them (the root when it is admitted), and the
    /// files that several components of one directory could own.
    pub(super) folders: Vec<Subject>,
    folder_index: BTreeMap<Location, usize>,
    /// The components that could own the files of such a folder.
    shared: BTreeMap<usize, Vec<Owner>>,
    workspaces: Vec<Workspace>,
    pub(super) found: Vec<Found>,
    /// Sections whose inputs were cut, unavailable or partly unreadable. Their
    /// totals are lower bounds.
    pub(super) partial: BTreeSet<ProfileFocus>,
    /// A byte, count or work bound cut the scan.
    pub(super) size_cut: bool,
    /// The deadline passed. The claims found are kept, but their order and
    /// totals are not established, so no claim page continues.
    pub(super) interrupted: bool,
    /// Every manifest that was read has been looked at for a component.
    components_built: bool,
    /// A bound ended the listing or the manifest reads, so any component may
    /// be missing.
    manifests_cut: bool,
    /// Manifests that may declare a component this scan could not name.
    unnamed: Vec<Location>,
    /// The claim budget.
    claims: usize,
    pub(super) spent: ProfileWork,
}

impl Scan {
    fn cut(&mut self, sections: &[ProfileFocus]) {
        self.partial.extend(sections);
        self.size_cut = true;
    }

    /// The deadline passed: what completed is kept and every section is a
    /// lower bound.
    pub(super) fn interrupt(&mut self) {
        self.interrupted = true;
        self.partial.extend(ALL);
    }

    fn push(&mut self, found: Found) {
        if self.found.len() >= self.claims {
            self.cut(&ALL);
            return;
        }
        self.found.push(found);
    }

    pub(super) fn owner_subject(&self, owner: Owner) -> &Subject {
        match owner {
            Owner::Component(index) => &self.components[index].subject,
            Owner::Folder(index) => &self.folders[index],
        }
    }

    /// The components that could own `at`: the one whose manifest it is,
    /// otherwise every component of the deepest directory that contains it.
    fn components_of(&self, at: &Location) -> Vec<usize> {
        if let Some(own) = self.components.iter().position(|c| c.manifest == *at) {
            return vec![own];
        }
        let mut deepest = 0usize;
        let mut found = Vec::new();
        for (index, component) in self.components.iter().enumerate() {
            let depth = component.dir.path.len();
            if component.ecosystem == Ecosystem::Solution
                || component.dir.source_root_id != at.source_root_id
                || !within(&component.dir.path, &at.path)
                || (!found.is_empty() && depth < deepest)
            {
                continue;
            }
            if depth > deepest {
                found.clear();
            }
            deepest = depth;
            found.push(index);
        }
        found
    }

    /// Whether every component of the member is known.
    pub(super) fn discovered(&self) -> bool {
        self.components_built && !self.manifests_cut && self.unnamed.is_empty()
    }

    /// Whether no unread or unnamed manifest could own `at` as closely as a
    /// component in `dir` does.
    fn settled(&self, at: &Location, dir: &Location) -> bool {
        self.components_built
            && !self.manifests_cut
            && !self.unnamed.iter().any(|manifest| {
                let other = directory(&manifest.path);
                !is_solution(&manifest.path)
                    && manifest.source_root_id == at.source_root_id
                    && within(other, &at.path)
                    && other.len() >= dir.path.len()
            })
    }

    /// What an admitted location belongs to: the component its manifest
    /// declares, the one nearest component around it, every candidate when
    /// that is not settled, else the folder anchor above it when that anchor
    /// holds listed files.
    pub(super) fn nearest(&self, admits: &dyn Fn(&Location) -> bool, at: &Location) -> Nearest {
        let found = self.components_of(at);
        let Some(first) = found.first() else {
            return self
                .folder_index
                .get(&anchor(admits, at))
                .map_or(Nearest::Nothing, |index| {
                    Nearest::Owner(Owner::Folder(*index))
                });
        };
        let first = &self.components[*first];
        let settled = first.manifest == *at || self.settled(at, &first.dir);
        match found.as_slice() {
            [one] if settled => Nearest::Owner(Owner::Component(*one)),
            _ => Nearest::Components { found, settled },
        }
    }

    /// The components a claim of `owner` is also evidence for.
    fn sharing(&self, owner: Owner) -> Vec<Owner> {
        match owner {
            Owner::Folder(index) => self.shared.get(&index).cloned().unwrap_or_default(),
            Owner::Component(_) => Vec::new(),
        }
    }
}

/// What an active path belongs to.
pub(super) enum Nearest {
    Owner(Owner),
    /// Components of one directory, none of them established as the owner.
    /// Without `settled`, more may exist.
    Components {
        found: Vec<usize>,
        settled: bool,
    },
    Nothing,
}

/// One manifest or lockfile and the signals it states.
struct Manifest {
    file: IndexedFile,
    saved: SavedText,
    signals: Vec<ProjectSignal>,
    /// Whether the reader understood every part of the file.
    complete: bool,
}

/// The claims of one join, kept as they are produced within the room the
/// claim budget leaves. Whatever ends the join, they reach the scan.
struct Sink {
    found: Vec<Found>,
    room: usize,
    full: bool,
    /// Sections in which the join left out something it could not support.
    partial: BTreeSet<ProfileFocus>,
}

impl Sink {
    fn new(scan: &Scan) -> Self {
        Self {
            found: Vec::new(),
            room: scan.claims.saturating_sub(scan.found.len()),
            full: false,
            partial: BTreeSet::new(),
        }
    }

    fn push(&mut self, found: Found) {
        if self.found.len() < self.room {
            self.found.push(found);
        } else {
            self.full = true;
        }
    }

    fn settle(self, scan: &mut Scan) {
        if self.full {
            scan.cut(&ALL);
        }
        scan.partial.extend(self.partial);
        scan.found.extend(self.found);
    }
}

struct Member<'a> {
    name: &'a str,
    evidence: &'a dyn ProfileEvidence,
    revision: RevisionToken,
    entry_names: &'a [String],
    files: Vec<IndexedFile>,
}

/// Saved-text reads under what is left of the selection-wide budgets, and
/// the deadline.
struct Work<'a> {
    expired: &'a dyn Fn() -> bool,
    reads: u64,
    bytes: usize,
}

enum Read {
    Text(SavedText),
    /// Not kept as UTF-8 text, or larger than its bounds.
    Unreadable,
    /// The selection-wide read budget is spent.
    Budget,
}

impl Work<'_> {
    fn check(&self) -> Result<()> {
        if (self.expired)() {
            return Err(Interrupted.into());
        }
        Ok(())
    }

    /// One saved text, admitted against the reads and text bytes that remain:
    /// a read never takes more than the remaining allowance.
    fn read(&mut self, member: &Member<'_>, at: &Location, text: usize) -> Result<Read> {
        self.check()?;
        if self.reads == 0 || self.bytes == 0 {
            return Ok(Read::Budget);
        }
        self.reads -= 1;
        let bound = text.min(self.bytes);
        let limits = TextLimits {
            text: bound,
            object: bound * OBJECT_FACTOR,
        };
        Ok(match member.evidence.text(at, limits)? {
            Some(saved) => {
                self.bytes = self.bytes.saturating_sub(saved.text.len());
                Read::Text(saved)
            }
            // Within its own bound it might have been read: a budget cut.
            None if bound < text => Read::Budget,
            None => Read::Unreadable,
        })
    }
}

/// Run every rule over one member, within `budget`.
pub(super) fn scan(
    member: &ProfileMember<'_>,
    budget: ProfileWork,
    include_loose_tests: bool,
) -> Result<Scan> {
    let bounded = |value: u64| usize::try_from(value).unwrap_or(usize::MAX);
    let mut scan = Scan {
        claims: bounded(budget.claims),
        ..Scan::default()
    };
    let mut work = Work {
        expired: member.expired,
        reads: budget.reads,
        bytes: bounded(budget.read_bytes),
    };
    match run(member, include_loose_tests, &mut scan, &mut work) {
        Ok(()) => {}
        // What completed is kept; every section becomes a lower bound.
        Err(error) if interrupted(&error) => scan.interrupt(),
        Err(error) => return Err(error),
    }
    scan.spent = ProfileWork {
        claims: scan.found.len() as u64,
        ..budget.less(ProfileWork {
            claims: 0,
            reads: work.reads,
            read_bytes: work.bytes as u64,
        })
    };
    fence(member.admits, &mut scan);
    Ok(scan)
}

fn run(
    selected: &ProfileMember<'_>,
    include_loose_tests: bool,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<()> {
    work.check()?;
    let id = selected.evidence.index_id();
    let admits = |at: &Location| {
        at.index_id == id
            && !segments(&at.path).any(|segment| SKIPPED.contains(&segment))
            && (selected.admits)(at)
    };
    let listed = selected.evidence.files(&admits, selected.expired)?;
    match listed.cut {
        Some(Cut::Time) => return Err(Interrupted.into()),
        Some(Cut::Size) => {
            scan.manifests_cut = true;
            scan.cut(&ALL);
        }
        None => {}
    }
    let member = Member {
        name: selected.folder,
        evidence: selected.evidence,
        revision: selected.evidence.revision(),
        entry_names: selected.entry_names,
        // The evidence filtered already; check again, so a file outside the
        // selection can never reach a rule.
        files: listed
            .files
            .into_iter()
            .filter(|file| admits(&file.at))
            .collect(),
    };
    let manifests = read_manifests(&member, scan, work)?;
    components(selected.admits, &member, &manifests, scan, work)?;
    workspaces(&manifests, scan, work)?;
    let owned = owners(selected.admits, &member, scan, work)?;
    manifest_claims(selected.admits, &member, &manifests, &owned, scan, work)?;
    lockfile_claims(&member, &manifests, &owned, scan, work)?;
    let cite = Citer::new(&member);
    languages(&member, &owned, &cite, scan, work)?;
    let loose_tests = tests(&member, &manifests, &owned, &cite, scan, work)?;
    entries(&member, &owned, &cite, scan, work)?;
    guidance(&member, &owned, &cite, scan, work)?;
    requirements(&member, &owned, &cite, scan, work)?;
    office(&member, &owned, scan, work)?;
    if include_loose_tests && let Some((covered_tests, test_reads)) = loose_tests {
        loose_test_files(
            &member,
            &owned,
            &cite,
            &covered_tests,
            test_reads,
            scan,
            work,
        )?;
    }
    layout(selected.admits, &member, &owned, scan, work)
}

fn segments(path: &str) -> impl Iterator<Item = &str> {
    path.split('/')
}

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn extension(path: &str) -> String {
    basename(path)
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Whether `path` is `directory` or lies below it.
fn within(directory: &str, path: &str) -> bool {
    directory.is_empty()
        || path == directory
        || path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn in_fixture(path: &str) -> bool {
    segments(path).any(|segment| FIXTURES.contains(&segment))
}

fn at_path(at: &Location, path: &str) -> Location {
    Location {
        path: path.to_owned(),
        ..at.clone()
    }
}

/// The shallowest admitted directory above `at`, or `at` itself when only the
/// file is admitted.
pub(super) fn anchor(admits: &dyn Fn(&Location) -> bool, at: &Location) -> Location {
    let parts: Vec<&str> = at.path.split('/').collect();
    for depth in 0..parts.len() {
        let place = at_path(at, &parts[..depth].join("/"));
        if admits(&place) {
            return place;
        }
    }
    at.clone()
}

/// The subject of a folder anchor.
pub(super) fn anchor_subject(member_name: &str, place: &Location, file: bool) -> Subject {
    let (kind, name) = if file {
        (SubjectKind::File, basename(&place.path).to_owned())
    } else if place.path.is_empty() {
        (SubjectKind::Folder, member_name.to_owned())
    } else {
        (SubjectKind::Directory, basename(&place.path).to_owned())
    };
    Subject {
        kind,
        at: place.clone(),
        location: None,
        name,
    }
}

/// Cites saved lines of one member's files.
struct Citer {
    revision: RevisionToken,
}

impl Citer {
    fn new(member: &Member<'_>) -> Self {
        Self {
            revision: member.revision,
        }
    }

    fn lines(
        &self,
        at: &Location,
        saved: &SavedText,
        start: usize,
        end: usize,
    ) -> EvidenceCitation {
        EvidenceCitation {
            at: at.clone(),
            revision: self.revision,
            content_hash: saved.content_hash,
            location: DocumentLocation::Lines { start, end },
            cells: None,
        }
    }

    /// Every line a statement needs, cited apart unless they touch: first the
    /// one that states it, then those that say in which table, group or entry
    /// it stands.
    fn signal(
        &self,
        at: &Location,
        saved: &SavedText,
        signal: &ProjectSignal,
    ) -> Vec<EvidenceCitation> {
        self.joined(
            at,
            saved,
            (signal.start_line, signal.end_line),
            signal.context.iter().copied(),
        )
    }

    /// `own` and `others` of one file, with touching lines cited as one span
    /// and the span that holds `own` first.
    fn joined(
        &self,
        at: &Location,
        saved: &SavedText,
        own: (usize, usize),
        others: impl IntoIterator<Item = (usize, usize)>,
    ) -> Vec<EvidenceCitation> {
        let mut spans: Vec<(usize, usize)> = others.into_iter().chain([own]).collect();
        spans.sort_unstable();
        let mut touching: Vec<(usize, usize)> = Vec::new();
        for (start, end) in spans {
            match touching.last_mut() {
                Some(last) if start <= last.1 + 1 => last.1 = last.1.max(end),
                _ => touching.push((start, end)),
            }
        }
        touching.sort_by_key(|(start, end)| !(*start <= own.0 && own.1 <= *end));
        touching
            .into_iter()
            .map(|(start, end)| self.lines(at, saved, start, end))
            .collect()
    }

    /// The whole saved file, when it has a line.
    fn whole(&self, at: &Location, saved: &SavedText) -> Option<EvidenceCitation> {
        let lines = saved.text.lines().count();
        (lines > 0).then(|| self.lines(at, saved, 1, lines))
    }
}

/// A claim of `section`, one of the sections its rule publishes.
fn claim(
    rule: &RuleSupport,
    section: ProfileFocus,
    subject: Subject,
    statement: Statement,
    basis: ClaimBasis,
    citations: Vec<EvidenceCitation>,
    gaps: Vec<ClaimGap>,
) -> Claim {
    debug_assert!(basis == ClaimBasis::Unknown || !citations.is_empty());
    debug_assert!(rule.sections.contains(&section));
    Claim {
        section,
        subject,
        statement,
        basis,
        rule: rule.reference(),
        citations,
        counterevidence: Vec::new(),
        gaps,
    }
}

fn property(property: Property, value: impl Into<String>) -> Statement {
    Statement::Property {
        property,
        value: value.into(),
    }
}

/// The sections a manifest that could not be read in full leaves partial.
fn fed_by(path: &str) -> &'static [ProfileFocus] {
    if is_solution(path) {
        &[ProfileFocus::Components]
    } else {
        &MANIFEST_SECTIONS
    }
}

fn is_lock(path: &str) -> bool {
    matches!(basename(path), "Cargo.lock" | "package-lock.json")
}

fn read_manifests(
    member: &Member<'_>,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<Vec<Manifest>> {
    let mut manifests = Vec::new();
    let files = member
        .files
        .iter()
        .filter(|file| airk_ingest::reads_project_signals(&file.at.path));
    for (read, file) in files.enumerate() {
        if read == MAX_MANIFESTS {
            scan.manifests_cut = true;
            scan.cut(&MANIFEST_SECTIONS);
            break;
        }
        // Until it is read and names its component, one may be missing here.
        let unnamed = |scan: &mut Scan| {
            if !is_lock(&file.at.path) {
                scan.unnamed.push(file.at.clone());
            }
            scan.partial.extend(fed_by(&file.at.path));
        };
        let limit = if is_lock(&file.at.path) {
            MAX_LOCK
        } else {
            MAX_TEXT
        };
        let saved = match work.read(member, &file.at, limit)? {
            Read::Text(saved) => saved,
            Read::Unreadable => {
                unnamed(scan);
                continue;
            }
            Read::Budget => {
                scan.manifests_cut = true;
                scan.cut(&MANIFEST_SECTIONS);
                break;
            }
        };
        // A file the reader cannot parse within its bounds is a gap, not an error.
        match project_signals(&file.at.path, &saved.text) {
            Ok(Some(read)) => {
                if !read.complete {
                    if read.signals.iter().any(names_component) {
                        scan.partial.extend(fed_by(&file.at.path));
                    } else {
                        unnamed(scan);
                    }
                }
                manifests.push(Manifest {
                    file: file.clone(),
                    saved,
                    signals: read.signals,
                    complete: read.complete,
                });
            }
            Ok(None) => {}
            Err(_) => unnamed(scan),
        }
    }
    Ok(manifests)
}

/// Only an unconditional name is a component's identity.
fn names_component(signal: &ProjectSignal) -> bool {
    signal.kind == SignalKind::Package && signal.condition.is_none()
}

fn ecosystem(path: &str) -> Ecosystem {
    match basename(path) {
        "Cargo.toml" | "Cargo.lock" => Ecosystem::Cargo,
        "package.json" | "package-lock.json" => Ecosystem::Npm,
        "pyproject.toml" => Ecosystem::Python,
        "composer.json" => Ecosystem::Composer,
        "go.mod" => Ecosystem::Go,
        name if is_solution(name) => Ecosystem::Solution,
        _ => Ecosystem::Dotnet,
    }
}

fn manifest_kind(ecosystem: Ecosystem) -> (&'static RuleSupport, &'static str) {
    match ecosystem {
        Ecosystem::Cargo => (&rules::CARGO, "cargo package"),
        Ecosystem::Npm => (&rules::NPM, "npm package"),
        Ecosystem::Python => (&rules::PYTHON, "python project"),
        Ecosystem::Composer => (&rules::COMPOSER, "composer package"),
        Ecosystem::Go => (&rules::GO, "go module"),
        Ecosystem::Dotnet => (&rules::DOTNET, ".NET project"),
        Ecosystem::Solution => (&rules::SOLUTION, ".NET solution"),
    }
}

/// A place a manifest speaks for: its directory when that is admitted,
/// otherwise the admitted manifest itself.
fn manifest_place(
    admits: &dyn Fn(&Location) -> bool,
    member: &Member<'_>,
    manifest: &Location,
) -> Subject {
    let dir = at_path(manifest, directory(&manifest.path));
    if admits(&dir) {
        anchor_subject(member.name, &dir, false)
    } else {
        anchor_subject(member.name, manifest, true)
    }
}

fn components(
    admits: &dyn Fn(&Location) -> bool,
    member: &Member<'_>,
    manifests: &[Manifest],
    scan: &mut Scan,
    work: &Work<'_>,
) -> Result<()> {
    for manifest in manifests {
        work.check()?;
        let at = &manifest.file.at;
        if is_lock(&at.path) {
            continue;
        }
        let Some(package) = manifest
            .signals
            .iter()
            .find(|signal| names_component(signal))
        else {
            continue;
        };
        let dir = at_path(at, directory(&at.path));
        let place = if admits(&dir) {
            dir.clone()
        } else {
            at.clone()
        };
        scan.components.push(Component {
            ecosystem: ecosystem(&at.path),
            subject: Subject {
                kind: SubjectKind::Component,
                at: place,
                location: None,
                name: package.name.clone(),
            },
            dir,
            manifest: at.clone(),
            declared: Citer::new(member).lines(
                at,
                &manifest.saved,
                package.start_line,
                package.end_line,
            ),
            weight: 0,
            fixture: in_fixture(&at.path),
        });
    }
    scan.components_built = true;
    Ok(())
}

/// Workspaces whose written member patterns prove membership, one ecosystem
/// each, less the members they exclude. A workspace manifest the reader did
/// not fully understand, or a pattern this rule does not interpret (`**`), is
/// not joined: its membership and lock coverage stay a visible gap.
fn workspaces(manifests: &[Manifest], scan: &mut Scan, work: &Work<'_>) -> Result<()> {
    for manifest in manifests {
        work.check()?;
        let at = &manifest.file.at;
        let kind = ecosystem(&at.path);
        if is_lock(&at.path) || !matches!(kind, Ecosystem::Cargo | Ecosystem::Npm) {
            continue;
        }
        let written = |wanted: SignalKind| {
            manifest
                .signals
                .iter()
                .filter(move |signal| signal.kind == wanted)
                .filter_map(|signal| signal.value.as_deref())
        };
        if written(SignalKind::WorkspaceMember).next().is_none() {
            continue;
        }
        let interpretable = written(SignalKind::WorkspaceMember)
            .chain(written(SignalKind::WorkspaceExclude))
            .all(|pattern| !pattern.contains("**"));
        if !manifest.complete || !interpretable {
            scan.partial
                .extend([ProfileFocus::Components, ProfileFocus::Dependencies]);
            continue;
        }
        let dir = directory(&at.path);
        let patterns: Vec<String> = written(SignalKind::WorkspaceMember)
            .filter_map(|pattern| resolve(dir, pattern))
            .collect();
        let mut workspace = Workspace {
            ecosystem: kind,
            dir: at_path(at, dir),
            manifest: at.clone(),
            // An exclusion that climbs out of the root excludes nothing here.
            excludes: written(SignalKind::WorkspaceExclude)
                .filter_map(|pattern| resolve(dir, pattern))
                .collect(),
            members: Vec::new(),
        };
        for (index, c) in scan.components.iter().enumerate() {
            work.check()?;
            let member = c.ecosystem == kind
                && c.dir.source_root_id == at.source_root_id
                && (c.manifest == *at
                    || (patterns.iter().any(|pattern| glob(pattern, &c.dir.path))
                        && !workspace.excludes(&c.dir.path)));
            if member {
                workspace.members.push(index);
            }
        }
        scan.workspaces.push(workspace);
    }
    Ok(())
}

/// The owner of every admitted file, each folder anchor, and each
/// component's weight: the source files it owns. Files that several
/// components of one directory could own belong to that directory, are
/// evidence for each of them and count in the weight of each.
fn owners(
    admits: &dyn Fn(&Location) -> bool,
    member: &Member<'_>,
    scan: &mut Scan,
    work: &Work<'_>,
) -> Result<BTreeMap<Location, Owner>> {
    let mut owned = BTreeMap::new();
    for file in &member.files {
        work.check()?;
        let candidates = scan.components_of(&file.at);
        for component in &candidates {
            let component = &mut scan.components[*component];
            if !component.fixture && is_source(file) {
                component.weight += 1;
            }
        }
        let owner = match candidates.as_slice() {
            [component] => Owner::Component(*component),
            several => {
                let place = match several.first() {
                    Some(first) if admits(&scan.components[*first].dir) => {
                        scan.components[*first].dir.clone()
                    }
                    _ => anchor(admits, &file.at),
                };
                let folder = match scan.folder_index.get(&place) {
                    Some(folder) => *folder,
                    None => {
                        let folder = scan.folders.len();
                        let file_anchor = place == file.at;
                        scan.folders
                            .push(anchor_subject(member.name, &place, file_anchor));
                        scan.folder_index.insert(place, folder);
                        if !several.is_empty() {
                            let several = several.iter().copied().map(Owner::Component);
                            scan.shared.insert(folder, several.collect());
                        }
                        folder
                    }
                };
                Owner::Folder(folder)
            }
        };
        owned.insert(file.at.clone(), owner);
    }
    Ok(owned)
}

/// The written table a dependency came from, kept in its condition.
fn scope_label(ecosystem: Ecosystem, scope: DependencyScope) -> Option<&'static str> {
    use DependencyScope::*;
    match (ecosystem, scope) {
        (_, Normal) => None,
        (Ecosystem::Cargo, Development) => Some("dev-dependencies"),
        (Ecosystem::Cargo, Build) => Some("build-dependencies"),
        (Ecosystem::Npm, Development) => Some("devDependencies"),
        (Ecosystem::Npm, Peer) => Some("peerDependencies"),
        (Ecosystem::Npm, Optional) => Some("optionalDependencies"),
        (Ecosystem::Composer, Development) => Some("require-dev"),
        _ => None,
    }
}

/// Every written guard of a declaration: its table, its condition and `optional`.
fn condition(ecosystem: Ecosystem, signal: &ProjectSignal) -> Option<String> {
    conjunction(
        scope_label(ecosystem, signal.scope)
            .into_iter()
            .chain(signal.condition.as_deref())
            .chain(signal.optional.then_some("optional")),
    )
}

/// Join `written` to `directory` within the root. `None` when it climbs out.
pub(super) fn resolve(directory: &str, written: &str) -> Option<String> {
    let mut parts: Vec<&str> = directory.split('/').filter(|p| !p.is_empty()).collect();
    for part in written.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// `*` matches within one path segment.
pub(super) fn glob(pattern: &str, path: &str) -> bool {
    let patterns: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let paths: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    patterns.len() == paths.len()
        && patterns.iter().zip(&paths).all(|(pattern, segment)| {
            let pieces: Vec<&str> = pattern.split('*').collect();
            if pieces.len() == 1 {
                return pattern == segment;
            }
            let mut rest = *segment;
            for (index, piece) in pieces.iter().enumerate() {
                if index == 0 {
                    let Some(after) = rest.strip_prefix(piece) else {
                        return false;
                    };
                    rest = after;
                } else if index == pieces.len() - 1 {
                    return rest.ends_with(piece);
                } else {
                    let Some(at) = rest.find(piece) else {
                        return false;
                    };
                    rest = &rest[at + piece.len()..];
                }
            }
            true
        })
}

/// Where a relationship points, and the citations beyond the declaring line.
struct Target {
    target: RelationTarget,
    citations: Vec<EvidenceCitation>,
    gaps: Vec<ClaimGap>,
}

impl Target {
    fn unresolved(written: &str) -> Self {
        Self {
            target: RelationTarget::Unresolved {
                written: written.to_owned(),
                candidates: Vec::new(),
            },
            citations: Vec::new(),
            gaps: Vec::new(),
        }
    }

    fn outside() -> Self {
        Self {
            target: RelationTarget::OutsideSelection {},
            citations: Vec::new(),
            gaps: vec![ClaimGap::OutsideSelection],
        }
    }

    fn resolved(component: &Component) -> Self {
        Self {
            target: RelationTarget::Resolved {
                subject: component.subject.clone(),
            },
            citations: vec![component.declared.clone()],
            gaps: Vec::new(),
        }
    }
}

/// A written path from the declaring manifest: the component of the same
/// ecosystem it names, an admitted place nothing declares, or outside. An
/// edge resolves only when the written place and the component's own location
/// are both inside the selection.
fn path_target(
    admits: &dyn Fn(&Location) -> bool,
    scan: &Scan,
    manifest: &Manifest,
    kind: Ecosystem,
    signal: &ProjectSignal,
    written: &str,
) -> Target {
    let at = &manifest.file.at;
    let Some(path) = resolve(directory(&at.path), written) else {
        return Target::outside();
    };
    let place = at_path(at, &path);
    if !admits(&place) {
        return Target::outside();
    }
    // A project file is named itself, any other package by its directory.
    let reference = matches!(
        signal.kind,
        SignalKind::ProjectReference | SignalKind::SolutionProject
    );
    let kind = match kind {
        Ecosystem::Solution => Ecosystem::Dotnet,
        kind => kind,
    };
    let matched = scan.components.iter().find(|c| {
        c.ecosystem == kind
            && if reference {
                c.manifest == place
            } else {
                c.dir == place
            }
    });
    match matched {
        Some(component) if admits(&component.subject.at) => Target::resolved(component),
        Some(_) => Target::outside(),
        None => Target::unresolved(&signal.name),
    }
}

/// Which local `replace` answers each `require` of one Go module, by position,
/// and the modules of the replacements that answer none. A replacement adds no
/// dependency of its own: it applies to a module the file requires, at the
/// version it names or, written for no version, at any that no other
/// replacement names. When the one that applies is not local, or two apply,
/// nothing is joined.
fn go_replacements(signals: &[ProjectSignal]) -> (BTreeMap<usize, usize>, BTreeSet<&str>) {
    let replacement = |signal: &ProjectSignal| {
        matches!(
            signal.kind,
            SignalKind::PathDependency | SignalKind::Replacement
        )
    };
    let written_for = |wanted: &ProjectSignal, version: Option<&str>| -> Vec<usize> {
        signals
            .iter()
            .enumerate()
            .filter(|(_, signal)| {
                replacement(signal)
                    && signal.name == wanted.name
                    && signal.condition.as_deref() == version
            })
            .map(|(index, _)| index)
            .collect()
    };
    let mut joined = BTreeMap::new();
    for (index, require) in signals.iter().enumerate() {
        if require.kind != SignalKind::Dependency {
            continue;
        }
        let mut applies = match require.value.as_deref() {
            Some(version) => written_for(require, Some(version)),
            None => Vec::new(),
        };
        if applies.is_empty() {
            applies = written_for(require, None);
        }
        if let [replace] = applies[..]
            && signals[replace].kind == SignalKind::PathDependency
        {
            joined.insert(index, replace);
        }
    }
    let answered: BTreeSet<usize> = joined.values().copied().collect();
    let unjoined = signals
        .iter()
        .enumerate()
        .filter(|(index, signal)| replacement(signal) && !answered.contains(index))
        .map(|(_, signal)| signal.name.as_str())
        .collect();
    (joined, unjoined)
}

fn manifest_claims(
    admits: &dyn Fn(&Location) -> bool,
    member: &Member<'_>,
    manifests: &[Manifest],
    owned: &BTreeMap<Location, Owner>,
    scan: &mut Scan,
    work: &Work<'_>,
) -> Result<()> {
    let mut sink = Sink::new(scan);
    let outcome = join_manifests(admits, member, manifests, owned, scan, work, &mut sink);
    sink.settle(scan);
    outcome
}

/// The claims each manifest states. A bare registry name is never joined to
/// a local component: only a written path that names one resolves.
fn join_manifests(
    admits: &dyn Fn(&Location) -> bool,
    member: &Member<'_>,
    manifests: &[Manifest],
    owned: &BTreeMap<Location, Owner>,
    scan: &Scan,
    work: &Work<'_>,
    sink: &mut Sink,
) -> Result<()> {
    let cite = Citer::new(member);
    for manifest in manifests {
        work.check()?;
        let at = &manifest.file.at;
        if is_lock(&at.path) {
            continue;
        }
        let kind = ecosystem(&at.path);
        let (rule, label) = manifest_kind(kind);
        let component = scan
            .components
            .iter()
            .position(|component| &component.manifest == at);
        let owner = component.map_or(owned[at], Owner::Component);
        let subject = match component {
            Some(index) => scan.components[index].subject.clone(),
            None => manifest_place(admits, member, at),
        };
        let found = |claim| Found {
            owner,
            related: Vec::new(),
            claim,
        };
        if let Some(index) = component {
            sink.push(found(claim(
                rule,
                ProfileFocus::Components,
                subject.clone(),
                property(Property::BuildTarget, label),
                ClaimBasis::Observed,
                vec![scan.components[index].declared.clone()],
                vec![],
            )));
        }
        let workspace = scan.workspaces.iter().find(|w| w.manifest == *at);
        let (replaced, unjoined) = match kind {
            Ecosystem::Go => go_replacements(&manifest.signals),
            _ => Default::default(),
        };
        if !unjoined.is_empty() {
            sink.partial.insert(ProfileFocus::Dependencies);
        }
        for (position, signal) in manifest.signals.iter().enumerate() {
            work.check()?;
            if sink.full {
                return Ok(());
            }
            let evidence = cite.signal(at, &manifest.saved, signal);
            let stated = DocumentLocation::Lines {
                start: signal.start_line,
                end: signal.end_line,
            };
            // A property under a written condition holds only sometimes.
            let conditional = signal.condition.is_some().then_some(ClaimGap::Ambiguous);
            let observed = |section, statement| {
                claim(
                    rule,
                    section,
                    subject.clone(),
                    statement,
                    ClaimBasis::Observed,
                    evidence.clone(),
                    conditional.into_iter().collect(),
                )
            };
            let declaration = |name: &str| Subject {
                kind: SubjectKind::DocumentPart,
                at: at.clone(),
                location: Some(stated.clone()),
                name: name.to_owned(),
            };
            let declared_version = |version: &str| {
                claim(
                    rule,
                    ProfileFocus::Dependencies,
                    declaration(&signal.name),
                    property(Property::DeclaredVersion, version),
                    ClaimBasis::Observed,
                    evidence.clone(),
                    vec![],
                )
            };
            let relation = |section, relation, target: Target, condition| {
                let mut citations = evidence.clone();
                citations.extend(target.citations);
                claim(
                    rule,
                    section,
                    subject.clone(),
                    Statement::Relation {
                        relation,
                        target: target.target,
                        condition,
                    },
                    ClaimBasis::Observed,
                    citations,
                    target.gaps,
                )
            };
            match signal.kind {
                SignalKind::Package
                | SignalKind::Resolved
                | SignalKind::WorkspaceExclude
                | SignalKind::Replacement => {}
                SignalKind::PackageVersion if component.is_some() => {
                    if let Some(version) = &signal.value {
                        sink.push(found(observed(
                            ProfileFocus::Stack,
                            property(Property::DeclaredVersion, version),
                        )));
                    }
                }
                SignalKind::PackageVersion => {}
                SignalKind::Sdk => {
                    let value = match &signal.value {
                        Some(version) => format!("{} {version}", signal.name),
                        None => signal.name.clone(),
                    };
                    sink.push(found(observed(
                        ProfileFocus::Stack,
                        property(Property::Sdk, value),
                    )));
                }
                SignalKind::Framework => {
                    sink.push(found(observed(
                        ProfileFocus::Stack,
                        property(Property::Framework, &signal.name),
                    )));
                }
                SignalKind::Entry => {
                    // The entry file, resolved and admitted, or no claim.
                    let Some(path) = signal
                        .value
                        .as_deref()
                        .and_then(|written| resolve(directory(&at.path), written))
                    else {
                        continue;
                    };
                    if component.is_some() && admits(&at_path(at, &path)) {
                        if path.len() > MAX_CLAIM_TEXT {
                            sink.partial.insert(ProfileFocus::Components);
                            continue;
                        }
                        sink.push(found(observed(
                            ProfileFocus::Components,
                            property(Property::EntryPoint, path),
                        )));
                    }
                }
                SignalKind::Script => {
                    // A declared test script: a declaration at its line, never
                    // a command to run or a check that passed.
                    if signal.name == "test" || signal.name.starts_with("test:") {
                        sink.push(found(relation(
                            ProfileFocus::Tests,
                            Relation::Declares,
                            Target {
                                target: RelationTarget::Resolved {
                                    subject: declaration(&signal.name),
                                },
                                citations: Vec::new(),
                                gaps: Vec::new(),
                            },
                            None,
                        )));
                    }
                }
                SignalKind::Dependency if replaced.contains_key(&position) => {
                    // The requirement and the replacement that applies to it
                    // make one edge, cited at both.
                    let replace = &manifest.signals[replaced[&position]];
                    let written = replace.value.as_deref().unwrap_or_default();
                    let mut target = path_target(admits, scan, manifest, kind, replace, written);
                    let withheld = matches!(target.target, RelationTarget::OutsideSelection {});
                    let mut citations = cite.signal(at, &manifest.saved, replace);
                    citations.append(&mut target.citations);
                    target.citations = citations;
                    sink.push(found(relation(
                        ProfileFocus::Dependencies,
                        Relation::DependsOn,
                        target,
                        condition(kind, replace),
                    )));
                    if let Some(version) = &signal.value
                        && !withheld
                    {
                        sink.push(found(declared_version(version)));
                    }
                }
                // Stated above with the requirement it answers, or left out.
                SignalKind::PathDependency if kind == Ecosystem::Go => {}
                SignalKind::Dependency => {
                    // A registry name, alias, URL or protocol: unresolved,
                    // with the requirement kept as written.
                    let mut target = Target::unresolved(&signal.name);
                    if unjoined.contains(signal.name.as_str()) {
                        // A replacement that is not followed is written too.
                        target.gaps.push(ClaimGap::Ambiguous);
                    }
                    sink.push(found(relation(
                        ProfileFocus::Dependencies,
                        Relation::DependsOn,
                        target,
                        condition(kind, signal),
                    )));
                    if let Some(version) = &signal.value {
                        sink.push(found(declared_version(version)));
                    }
                }
                SignalKind::PathDependency | SignalKind::ProjectReference => {
                    let Some(written) = &signal.value else {
                        continue;
                    };
                    let target = path_target(admits, scan, manifest, kind, signal, written);
                    // A withheld target is not named, not even by its version.
                    let withheld = matches!(target.target, RelationTarget::OutsideSelection {});
                    let kind_of = if signal.kind == SignalKind::ProjectReference {
                        Relation::References
                    } else {
                        Relation::DependsOn
                    };
                    sink.push(found(relation(
                        ProfileFocus::Dependencies,
                        kind_of,
                        target,
                        condition(kind, signal),
                    )));
                    if let Some(version) = &signal.version
                        && !withheld
                    {
                        sink.push(found(declared_version(version)));
                    }
                }
                SignalKind::WorkspaceMember => {
                    // Only a joined workspace states its members.
                    let (Some(pattern), Some(workspace)) = (&signal.value, workspace) else {
                        continue;
                    };
                    let base = directory(&at.path);
                    let Some(full) = resolve(base, pattern) else {
                        sink.push(found(relation(
                            ProfileFocus::Components,
                            Relation::Contains,
                            Target::outside(),
                            None,
                        )));
                        continue;
                    };
                    let contained: Vec<&Component> = workspace
                        .members
                        .iter()
                        .map(|index| &scan.components[*index])
                        .filter(|c| c.manifest != *at && glob(&full, &c.dir.path))
                        .collect();
                    if contained.is_empty() {
                        let fixed: Vec<&str> = full
                            .split('/')
                            .take_while(|part| !part.contains('*'))
                            .collect();
                        let target = if admits(&at_path(at, &fixed.join("/"))) {
                            Target::unresolved(pattern)
                        } else {
                            Target::outside()
                        };
                        sink.push(found(relation(
                            ProfileFocus::Components,
                            Relation::Contains,
                            target,
                            None,
                        )));
                    }
                    for component in contained {
                        // The pattern names the package's directory.
                        let target = if admits(&component.dir) && admits(&component.subject.at) {
                            Target::resolved(component)
                        } else {
                            Target::outside()
                        };
                        sink.push(found(relation(
                            ProfileFocus::Components,
                            Relation::Contains,
                            target,
                            None,
                        )));
                    }
                }
                SignalKind::SolutionProject => {
                    // Only a named solution has members: a folder or a file
                    // that merely holds the list is not one.
                    let (Some(written), Some(_)) = (&signal.value, component) else {
                        sink.partial.insert(ProfileFocus::Components);
                        continue;
                    };
                    let target = path_target(admits, scan, manifest, kind, signal, written);
                    sink.push(found(relation(
                        ProfileFocus::Components,
                        Relation::Contains,
                        target,
                        None,
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Resolved versions of a lockfile's own entries, for names that the
/// components it is proven to cover declare: the package in the lockfile's
/// directory, or the members of the workspace whose manifest is there. A
/// resolved version is a property of its entry, never merged into a declared
/// requirement or assigned to a component.
fn lockfile_claims(
    member: &Member<'_>,
    manifests: &[Manifest],
    owned: &BTreeMap<Location, Owner>,
    scan: &mut Scan,
    work: &Work<'_>,
) -> Result<()> {
    let mut sink = Sink::new(scan);
    let outcome = join_locks(member, manifests, owned, scan, work, &mut sink);
    sink.settle(scan);
    outcome
}

fn join_locks(
    member: &Member<'_>,
    manifests: &[Manifest],
    owned: &BTreeMap<Location, Owner>,
    scan: &Scan,
    work: &Work<'_>,
    sink: &mut Sink,
) -> Result<()> {
    let cite = Citer::new(member);
    let mut declared: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
    for manifest in manifests {
        work.check()?;
        let Some(component) = scan
            .components
            .iter()
            .position(|c| c.manifest == manifest.file.at)
        else {
            continue;
        };
        for signal in &manifest.signals {
            if matches!(
                signal.kind,
                SignalKind::Dependency | SignalKind::PathDependency
            ) {
                declared
                    .entry(component)
                    .or_default()
                    .insert(signal.name.as_str());
            }
        }
    }
    for manifest in manifests {
        work.check()?;
        let at = &manifest.file.at;
        if !is_lock(&at.path) {
            continue;
        }
        let kind = ecosystem(&at.path);
        let dir = at_path(at, directory(&at.path));
        let covered: Vec<usize> = match scan
            .workspaces
            .iter()
            .find(|w| w.ecosystem == kind && w.dir == dir)
        {
            Some(workspace) => workspace.members.clone(),
            None => scan
                .components
                .iter()
                .position(|c| c.ecosystem == kind && c.dir == dir)
                .into_iter()
                .collect(),
        };
        let owner = owned[at];
        for signal in &manifest.signals {
            work.check()?;
            if sink.full {
                return Ok(());
            }
            if signal.kind != SignalKind::Resolved {
                continue;
            }
            let related: Vec<Owner> = covered
                .iter()
                .filter(|component| {
                    declared
                        .get(*component)
                        .is_some_and(|names| names.contains(signal.name.as_str()))
                })
                .map(|component| Owner::Component(*component))
                .collect();
            let Some(version) = &signal.value else {
                continue;
            };
            if related.is_empty() {
                continue;
            }
            let entry = Subject {
                kind: SubjectKind::DocumentPart,
                at: at.clone(),
                location: Some(DocumentLocation::Lines {
                    start: signal.start_line,
                    end: signal.end_line,
                }),
                name: signal.name.clone(),
            };
            sink.push(Found {
                owner,
                related,
                claim: claim(
                    &rules::LOCKFILES,
                    ProfileFocus::Dependencies,
                    entry,
                    property(Property::ResolvedVersion, version),
                    ClaimBasis::Observed,
                    cite.signal(at, &manifest.saved, signal),
                    vec![],
                ),
            });
        }
    }
    Ok(())
}

fn is_source(file: &IndexedFile) -> bool {
    !file.language.is_empty()
        && !in_fixture(&file.at.path)
        && test_catalog::role(&file.at.path, &file.language) == FileRole::Source
}

fn languages(
    member: &Member<'_>,
    owned: &BTreeMap<Location, Owner>,
    cite: &Citer,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<()> {
    let mut groups: BTreeMap<(Owner, &str), Vec<&IndexedFile>> = BTreeMap::new();
    for file in member.files.iter().filter(|file| is_source(file)) {
        work.check()?;
        groups
            .entry((owned[&file.at], file.language.as_str()))
            .or_default()
            .push(file);
    }
    let mut reads = 0usize;
    for ((owner, language), files) in groups {
        work.check()?;
        let subject = scan.owner_subject(owner).clone();
        let mut citation = None;
        let mut gap = ClaimGap::UnsupportedFormat;
        for file in files.iter().take(TRIES) {
            if reads == MAX_LANGUAGE_READS {
                gap = ClaimGap::Budget;
                break;
            }
            reads += 1;
            match work.read(member, &file.at, MAX_TEXT)? {
                Read::Text(saved) => {
                    if let Some(whole) = cite.whole(&file.at, &saved) {
                        citation = Some(whole);
                        break;
                    }
                }
                Read::Unreadable => {}
                Read::Budget => {
                    gap = ClaimGap::Budget;
                    scan.cut(&[ProfileFocus::Stack]);
                    break;
                }
            }
        }
        let (basis, citations, gaps) = match citation {
            Some(citation) => (ClaimBasis::Observed, vec![citation], vec![]),
            None => (ClaimBasis::Unknown, vec![], vec![gap]),
        };
        scan.push(Found {
            owner,
            related: scan.sharing(owner),
            claim: claim(
                &rules::LANGUAGES,
                ProfileFocus::Stack,
                subject,
                property(Property::Language, language),
                basis,
                citations,
                gaps,
            ),
        });
    }
    Ok(())
}

/// The statement that makes a project file the test project its catalog entry
/// describes, among the statements its reader recognized: a Cargo package, an
/// npm script of the marker's name, or a .NET package reference or SDK whose
/// name holds a marker. A comment states none.
fn test_marker<'a>(manifest: &'a Manifest, markers: &[String]) -> Option<&'a ProjectSignal> {
    let kind = ecosystem(&manifest.file.at.path);
    manifest
        .signals
        .iter()
        .find(|signal| match (kind, signal.kind) {
            (Ecosystem::Cargo, SignalKind::Package) => names_component(signal),
            (Ecosystem::Npm, SignalKind::Script) => markers
                .iter()
                .any(|marker| marker.trim_matches('"') == signal.name),
            (Ecosystem::Dotnet, SignalKind::Dependency | SignalKind::Sdk) => markers
                .iter()
                .any(|marker| signal.name.contains(marker.as_str())),
            _ => false,
        })
}

/// Test projects the catalog recognizes, each with a test file it runs. The
/// claim carries the catalog's command template with its placeholders
/// unfilled: inert data, whose arguments are the claim's subject. It is
/// inferred from the project's declaration, the statement that marks it as a
/// test project ([`test_marker`]) and the test file, and cites all of them, or
/// it is not made.
fn tests<'a>(
    member: &'a Member<'_>,
    manifests: &[Manifest],
    owned: &BTreeMap<Location, Owner>,
    cite: &Citer,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<Option<(BTreeSet<&'a Location>, usize)>> {
    let catalog = test_catalog::catalog();
    // One pass, in location order: the test files of each catalog entry, and
    // the first few that belong to each component.
    let mut tests: BTreeMap<&str, Vec<&Location>> = BTreeMap::new();
    let mut own: BTreeMap<(&str, Owner), Vec<&Location>> = BTreeMap::new();
    for file in &member.files {
        work.check()?;
        if let Some(entry) = catalog.entry_for(&file.language)
            && test_catalog::role(&file.at.path, &file.language) == FileRole::Test
        {
            let id = entry.id.as_str();
            tests.entry(id).or_default().push(&file.at);
            let owner = owned[&file.at];
            for owner in scan.sharing(owner).into_iter().chain([owner]) {
                let first = own.entry((id, owner)).or_default();
                if first.len() < TRIES {
                    first.push(&file.at);
                }
            }
        }
    }
    let read_already: BTreeMap<&Location, &Manifest> = manifests
        .iter()
        .map(|manifest| (&manifest.file.at, manifest))
        .collect();
    let mut projects = 0usize;
    let mut reads = 0usize;
    let mut covered: BTreeSet<&Location> = BTreeSet::new();
    for file in &member.files {
        work.check()?;
        for entry in &catalog.entries {
            let (Some(commands), Some(marker)) = (&entry.commands, &entry.project) else {
                continue;
            };
            if !entry.is_project_file(&file.at.path) {
                continue;
            }
            work.check()?;
            let id = entry.id.as_str();
            let component = scan
                .components
                .iter()
                .position(|component| component.manifest == file.at);
            let witnesses: Vec<&Location> = match component {
                // A package runs its own tests, not those of one nested in it.
                Some(component) => own
                    .get(&(id, Owner::Component(component)))
                    .cloned()
                    .unwrap_or_default(),
                None => {
                    let base = directory(&file.at.path);
                    let prefix = if base.is_empty() {
                        String::new()
                    } else {
                        format!("{base}/")
                    };
                    // Those below `base` start here in location order.
                    let listed = tests.get(id).map_or(&[][..], Vec::as_slice);
                    let from = listed.partition_point(|test| {
                        (test.source_root_id, test.path.as_str())
                            < (file.at.source_root_id, prefix.as_str())
                    });
                    listed[from..]
                        .iter()
                        .copied()
                        .take_while(|test| {
                            test.source_root_id == file.at.source_root_id
                                && test.path.starts_with(&prefix)
                        })
                        .take(TRIES)
                        .collect()
                }
            };
            if witnesses.is_empty() {
                continue;
            }
            if projects == MAX_TEST_PROJECTS {
                scan.cut(&[ProfileFocus::Tests]);
                return Ok(None);
            }
            projects += 1;
            // The template is offered only when its arguments are known.
            let mut values = BTreeMap::new();
            values.insert("project", file.at.path.clone());
            if let Some(component) = component {
                values.insert("package", scan.components[component].subject.name.clone());
            }
            if test_catalog::expand(&commands.all, &values).is_none() {
                continue;
            }
            let marked = if marker.contains.is_empty() {
                None
            } else {
                // Without its recognized statements a file such as
                // `CMakeLists.txt` cannot show whether its marker is active.
                let Some(manifest) = read_already.get(&file.at) else {
                    scan.partial.insert(ProfileFocus::Tests);
                    continue;
                };
                let Some(signal) = test_marker(manifest, &marker.contains) else {
                    continue;
                };
                Some(signal)
            };
            let fetched;
            let saved = match read_already.get(&file.at) {
                Some(manifest) => &manifest.saved,
                None => match test_read(member, &file.at, &mut reads, scan, work)? {
                    Some(text) => {
                        fetched = text;
                        &fetched
                    }
                    None => continue,
                },
            };
            let (subject, mut citations) = match component {
                Some(component) => {
                    let component = &scan.components[component];
                    let declared = match &component.declared.location {
                        DocumentLocation::Lines { start, end } => (*start, *end),
                        _ => (1, 1),
                    };
                    (
                        component.subject.clone(),
                        cite.joined(
                            &file.at,
                            saved,
                            declared,
                            marked.into_iter().flat_map(|signal| {
                                [(signal.start_line, signal.end_line)]
                                    .into_iter()
                                    .chain(signal.context.iter().copied())
                            }),
                        ),
                    )
                }
                None => (
                    Subject {
                        kind: SubjectKind::File,
                        at: file.at.clone(),
                        location: None,
                        name: basename(&file.at.path).to_owned(),
                    },
                    match marked {
                        Some(signal) => cite.signal(&file.at, saved, signal),
                        None => cite.whole(&file.at, saved).into_iter().collect(),
                    },
                ),
            };
            let mut witness = None;
            for test in witnesses {
                if let Some(text) = test_read(member, test, &mut reads, scan, work)? {
                    witness = cite.whole(test, &text);
                }
                if witness.is_some() {
                    break;
                }
            }
            let Some(witness) = witness.filter(|_| !citations.is_empty()) else {
                // The project or its tests could not be shown.
                scan.partial.insert(ProfileFocus::Tests);
                continue;
            };
            citations.push(witness);
            let owner = owned[&file.at];
            scan.push(Found {
                owner,
                related: scan.sharing(owner),
                claim: claim(
                    &rules::TESTS,
                    ProfileFocus::Tests,
                    subject,
                    property(Property::TestCommand, &commands.all),
                    ClaimBasis::Inferred,
                    citations,
                    vec![],
                ),
            });
            // Mark every test file of this catalog entry that this test project
            // covers so `test-files` reports only uncovered test files.
            let listed = tests.get(id).map_or(&[][..], Vec::as_slice);
            match component {
                Some(component) => {
                    let target = Owner::Component(component);
                    for test in listed {
                        let test_owner = owned[*test];
                        if test_owner == target || scan.sharing(test_owner).contains(&target) {
                            covered.insert(*test);
                        }
                    }
                }
                None => {
                    let base = directory(&file.at.path);
                    let prefix = if base.is_empty() {
                        String::new()
                    } else {
                        format!("{base}/")
                    };
                    let from = listed.partition_point(|test| {
                        (test.source_root_id, test.path.as_str())
                            < (file.at.source_root_id, prefix.as_str())
                    });
                    for test in listed[from..].iter().copied().take_while(|test| {
                        test.source_root_id == file.at.source_root_id
                            && test.path.starts_with(&prefix)
                    }) {
                        covered.insert(test);
                    }
                }
            }
        }
    }
    Ok(Some((covered, reads)))
}

/// Uncovered test files, run after guidance and requirements so they never
/// starve core profile reads and skipped when a focused request asks for
/// another section.
fn loose_test_files(
    member: &Member<'_>,
    owned: &BTreeMap<Location, Owner>,
    cite: &Citer,
    covered: &BTreeSet<&Location>,
    mut reads: usize,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<()> {
    let mut per_owner: BTreeMap<Owner, usize> = BTreeMap::new();
    for file in &member.files {
        work.check()?;
        if test_catalog::role(&file.at.path, &file.language) != FileRole::Test
            || covered.contains(&file.at)
        {
            continue;
        }
        if in_fixture(&file.at.path) {
            scan.partial.insert(ProfileFocus::Tests);
            continue;
        }
        if file.at.path.len() > MAX_CLAIM_TEXT {
            scan.partial.insert(ProfileFocus::Tests);
            continue;
        }
        let owner = owned[&file.at];
        let shown = per_owner.entry(owner).or_default();
        if *shown == TEST_FILES_PER_OWNER {
            scan.partial.insert(ProfileFocus::Tests);
            continue;
        }
        if reads == MAX_TEST_READS {
            scan.cut(&[ProfileFocus::Tests]);
            break;
        }
        reads += 1;
        let saved = match work.read(member, &file.at, MAX_TEXT)? {
            Read::Text(saved) => saved,
            Read::Unreadable => {
                scan.partial.insert(ProfileFocus::Tests);
                continue;
            }
            Read::Budget => {
                scan.cut(&[ProfileFocus::Tests]);
                break;
            }
        };
        let Some(citation) = cite.whole(&file.at, &saved) else {
            scan.partial.insert(ProfileFocus::Tests);
            continue;
        };
        *shown += 1;
        let subject = scan.owner_subject(owner).clone();
        scan.push(Found {
            owner,
            related: scan.sharing(owner),
            claim: claim(
                &rules::TEST_FILES,
                ProfileFocus::Tests,
                subject,
                property(Property::TestFile, &file.at.path),
                ClaimBasis::Inferred,
                vec![citation],
                vec![],
            ),
        });
    }
    Ok(())
}

/// One read for a test project, or `None` when a bound or the file's form
/// denies it, which leaves the section a lower bound.
fn test_read(
    member: &Member<'_>,
    at: &Location,
    reads: &mut usize,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<Option<SavedText>> {
    if *reads == MAX_TEST_READS {
        scan.cut(&[ProfileFocus::Tests]);
        return Ok(None);
    }
    *reads += 1;
    Ok(match work.read(member, at, MAX_TEXT)? {
        Read::Text(saved) => Some(saved),
        Read::Unreadable => None,
        Read::Budget => {
            scan.cut(&[ProfileFocus::Tests]);
            None
        }
    })
}

fn entries(
    member: &Member<'_>,
    owned: &BTreeMap<Location, Owner>,
    cite: &Citer,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<()> {
    let names = member.entry_names;
    let mut per_owner: BTreeMap<Owner, usize> = BTreeMap::new();
    let mut reads = 0usize;
    for file in member.files.iter().filter(|file| is_source(file)) {
        work.check()?;
        let stem = test_catalog::stem_and_extension(&file.at.path).0;
        if !names.iter().any(|name| name == stem) {
            continue;
        }
        if file.at.path.len() > MAX_CLAIM_TEXT {
            scan.partial.insert(ProfileFocus::Components);
            continue;
        }
        let owner = owned[&file.at];
        let shown = per_owner.entry(owner).or_default();
        if *shown == ENTRIES_PER_OWNER {
            continue;
        }
        if reads == MAX_ENTRY_READS {
            scan.cut(&[ProfileFocus::Components]);
            break;
        }
        reads += 1;
        let saved = match work.read(member, &file.at, MAX_TEXT)? {
            Read::Text(saved) => saved,
            Read::Unreadable => continue,
            Read::Budget => {
                scan.cut(&[ProfileFocus::Components]);
                break;
            }
        };
        let Some(citation) = cite.whole(&file.at, &saved) else {
            continue;
        };
        *shown += 1;
        let subject = scan.owner_subject(owner).clone();
        scan.push(Found {
            owner,
            related: scan.sharing(owner),
            claim: claim(
                &rules::ENTRIES,
                ProfileFocus::Components,
                subject,
                property(Property::EntryPoint, &file.at.path),
                ClaimBasis::Inferred,
                vec![citation],
                vec![],
            ),
        });
    }
    Ok(())
}

fn is_guidance(path: &str) -> bool {
    let name = basename(path);
    matches!(
        name,
        "AGENTS.md" | "CLAUDE.md" | "GEMINI.md" | "CONTRIBUTING.md" | "CONTRACT.md"
    ) || path == ".github/copilot-instructions.md"
        || path.ends_with("/.github/copilot-instructions.md")
        || (extension(path) == "md"
            && segments(directory(path)).any(|segment| {
                matches!(
                    segment.to_ascii_lowercase().as_str(),
                    "adr" | "adrs" | "decisions"
                )
            }))
}

/// A delimiter run: its character and length.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fence {
    mark: char,
    length: usize,
}

/// The delimiter a line starts, with the text after its run: a Markdown
/// fence of three or more backticks or tildes indented at most three spaces,
/// whose backtick info string has no backtick, or in AsciiDoc a line of four
/// or more `-`, `.`, `+` or `/`: a listing, a literal, a passthrough or a
/// comment block.
fn fence_run(line: &str, asciidoc: bool) -> Option<(Fence, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let mark = rest.chars().next()?;
    let minimum = match mark {
        '`' | '~' => 3,
        '-' | '.' | '+' | '/' if asciidoc => 4,
        _ => return None,
    };
    let length = rest.len() - rest.trim_start_matches(mark).len();
    let after = &rest[length..];
    let valid = length >= minimum
        && match mark {
            '`' => !after.contains('`'),
            '~' => true,
            _ => after.trim().is_empty(),
        };
    valid.then_some((Fence { mark, length }, after))
}

/// One line of a document.
enum Line<'a> {
    /// The document's own text, without any comment written in it.
    Prose(Cow<'a, str>),
    /// Inside a comment, markup or a literal block: not read as a statement.
    /// Examples between fences are left out entirely.
    Hidden(&'a str),
}

/// What the next line of a document still stands in.
enum Inside {
    Fence(Fence),
    /// Ends with the first line that holds one of these.
    Until(&'static [&'static str]),
    /// Ends before an empty line.
    Paragraph,
}

const COMMENT_END: &[&str] = &["-->"];
const RAW_END: &[&str] = &["</pre>", "</script>", "</style>", "</textarea>"];

/// The Markdown HTML block a line starts: `Some(None)` when it also ends
/// there, `None` when the line starts no block. A tag that only might start
/// one counts, because a heading after it is then not certain.
fn html_block(line: &str) -> Option<Option<Inside>> {
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 || !rest.starts_with('<') {
        return None;
    }
    let lower = rest.to_ascii_lowercase();
    for (open, ends) in [
        ("<!--", COMMENT_END),
        ("<![cdata[", &["]]>"][..]),
        ("<!", &[">"][..]),
        ("<?", &["?>"][..]),
        ("<pre", RAW_END),
        ("<script", RAW_END),
        ("<style", RAW_END),
        ("<textarea", RAW_END),
    ] {
        let Some(after) = lower.strip_prefix(open) else {
            continue;
        };
        if ends == RAW_END && after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-') {
            continue;
        }
        let closed = ends.iter().any(|end| after.contains(end));
        return Some((!closed).then_some(Inside::Until(ends)));
    }
    let tag = lower[1..].trim_start_matches('/');
    let tag = tag.split('>').next().unwrap_or(tag);
    // `<https://…>` and `<mailto:…>` are links in ordinary text.
    let link = tag
        .split(char::is_whitespace)
        .next()
        .is_some_and(|name| name.contains([':', '@']));
    (tag.starts_with(|c: char| c.is_ascii_lowercase()) && !link).then_some(Some(Inside::Paragraph))
}

/// A line without the comments written in it, and whether the last one is
/// still open at its end. `<!--` in a code span is text.
fn without_comments(line: &str) -> (Cow<'_, str>, bool) {
    if !line.contains("<!--") {
        return (Cow::Borrowed(line), false);
    }
    let mut kept = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("<!--") {
        let quoted = (kept.matches('`').count() + rest[..at].matches('`').count()) % 2 == 1;
        if quoted {
            kept.push_str(&rest[..at + 4]);
            rest = &rest[at + 4..];
            continue;
        }
        kept.push_str(&rest[..at]);
        let Some(end) = rest[at..].find("-->") else {
            return (Cow::Owned(kept), true);
        };
        kept.push(' ');
        rest = &rest[at + end + 3..];
    }
    kept.push_str(rest);
    (Cow::Owned(kept), false)
}

/// An AsciiDoc block style that makes the next paragraph an example, a quote
/// or a comment.
fn literal_style(line: &str) -> bool {
    let Some(style) = line.trim_end().strip_prefix('[') else {
        return false;
    };
    let style = style.trim_end_matches(']');
    let name = style
        .split([',', '#', '.', '%'])
        .next()
        .unwrap_or(style)
        .trim();
    matches!(
        name,
        "source"
            | "listing"
            | "literal"
            | "pass"
            | "comment"
            | "verse"
            | "quote"
            | "stem"
            | "latexmath"
            | "asciimath"
    )
}

/// The lines of a document outside its examples. A Markdown fence closes
/// only on a run of its own character, at least as long, with nothing after
/// it; an AsciiDoc block closes only on its own delimiter. Comments, HTML
/// blocks and literal paragraphs are hidden, and so is a comment in the YAML
/// front matter of a Markdown file.
fn document_lines(text: &str, asciidoc: bool) -> impl Iterator<Item = (usize, Line<'_>)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let ends = |line: &str| matches!(line.trim_end(), "---" | "...");
    let front = (!asciidoc
        && text
            .lines()
            .next()
            .is_some_and(|line| line.trim_end() == "---"))
    .then(|| text.lines().skip(1).position(ends))
    .flatten()
    .map(|closing| closing + 1);
    let mut inside: Option<Inside> = None;
    text.lines().enumerate().filter_map(move |(index, line)| {
        let prose = Line::Prose(Cow::Borrowed(line));
        if front.is_some_and(|closing| index <= closing) {
            let comment = line.trim_start().starts_with('#');
            return Some((index, if comment { Line::Hidden(line) } else { prose }));
        }
        match inside.take() {
            Some(Inside::Fence(fence)) => {
                let closes = fence_run(line, asciidoc).is_some_and(|(run, after)| {
                    run.mark == fence.mark
                        && after.trim().is_empty()
                        && match run.mark {
                            '`' | '~' => run.length >= fence.length,
                            _ => run.length == fence.length,
                        }
                });
                if !closes {
                    inside = Some(Inside::Fence(fence));
                }
                // A comment or passthrough block is no example.
                return matches!(fence.mark, '/' | '+').then_some((index, Line::Hidden(line)));
            }
            Some(Inside::Until(ends)) => {
                let lower = line.to_ascii_lowercase();
                if !ends.iter().any(|end| lower.contains(end)) {
                    inside = Some(Inside::Until(ends));
                }
                return Some((index, Line::Hidden(line)));
            }
            Some(Inside::Paragraph) => {
                if line.trim().is_empty() {
                    return Some((index, prose));
                }
                // In AsciiDoc the styled block may be a delimited one.
                if !asciidoc || fence_run(line, asciidoc).is_none() {
                    inside = Some(Inside::Paragraph);
                    return Some((index, Line::Hidden(line)));
                }
            }
            None => {}
        }
        if let Some((run, _)) = fence_run(line, asciidoc) {
            inside = Some(Inside::Fence(run));
            return None;
        }
        if asciidoc {
            if literal_style(line) {
                inside = Some(Inside::Paragraph);
            }
            return Some((index, prose));
        }
        if let Some(block) = html_block(line) {
            inside = block;
            return Some((index, Line::Hidden(line)));
        }
        let (own, open) = without_comments(line);
        if open {
            inside = Some(Inside::Until(COMMENT_END));
        }
        Some((index, Line::Prose(own)))
    })
}

/// A line outside a quotation and an indented code block.
fn plain(line: &str) -> bool {
    !line.starts_with('\t') && !line.starts_with("    ") && !line.trim_start().starts_with('>')
}

/// The explicit status word in a guidance file's first lines, with the line of
/// its label and its own line. The label is the whole word `Status`, outside
/// examples and comments.
pub(super) fn status(text: &str) -> Option<(&'static str, usize, usize)> {
    let lines: Vec<(usize, Cow<'_, str>)> = document_lines(text, false)
        .take_while(|(index, _)| *index < STATUS_LINES)
        .filter_map(|(index, line)| match line {
            Line::Prose(line) => Some((index, line)),
            Line::Hidden(_) => None,
        })
        .collect();
    let word = |line: &str| -> Option<&'static str> {
        let word: String = line
            .trim_start_matches(|c: char| !c.is_ascii_alphabetic())
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect::<String>()
            .to_ascii_lowercase();
        STATUSES.iter().copied().find(|status| *status == word)
    };
    for (position, (index, line)) in lines.iter().enumerate() {
        // A quoted or indented status is an example, not the declaration.
        if !plain(line) {
            continue;
        }
        let bare = line
            .trim()
            .trim_start_matches(['#', '*', '-', ' ', '_'])
            .trim_start();
        let lower = bare.to_ascii_lowercase();
        let Some(rest) = lower.strip_prefix("status") else {
            continue;
        };
        // `Statuses` and `Status quo` are not the label.
        if !rest.is_empty() && !rest.starts_with([':', '*', '_']) {
            continue;
        }
        let rest = &bare[bare.len() - rest.len()..];
        if let Some(found) = word(rest.trim_start_matches([':', '*', '_', ' '])) {
            return Some((found, index + 1, index + 1));
        }
        // A `## Status` heading with the word on the next written line.
        if rest.trim_matches(['*', '_', ':', ' ']).is_empty()
            && let Some((next, text)) = lines[position + 1..]
                .iter()
                .find(|(_, line)| !line.trim().is_empty())
            && plain(text)
            && let Some(found) = word(text)
        {
            return Some((found, index + 1, next + 1));
        }
    }
    None
}

fn guidance(
    member: &Member<'_>,
    owned: &BTreeMap<Location, Owner>,
    cite: &Citer,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<()> {
    let files = member
        .files
        .iter()
        .filter(|file| is_guidance(&file.at.path));
    for (reads, file) in files.enumerate() {
        work.check()?;
        if reads == MAX_GUIDANCE {
            scan.cut(&[ProfileFocus::Guidance]);
            break;
        }
        let saved = match work.read(member, &file.at, MAX_TEXT)? {
            Read::Text(saved) => Some(saved),
            Read::Unreadable => None,
            Read::Budget => {
                scan.cut(&[ProfileFocus::Guidance]);
                break;
            }
        };
        let subject = Subject {
            kind: SubjectKind::File,
            at: file.at.clone(),
            location: None,
            name: basename(&file.at.path).to_owned(),
        };
        let found = saved
            .as_ref()
            .and_then(|saved| status(&saved.text).map(|found| (saved, found)));
        let claim = match found {
            Some((saved, (word, label, line))) => claim(
                &rules::GUIDANCE,
                ProfileFocus::Guidance,
                subject,
                property(Property::GuidanceStatus, word),
                ClaimBasis::Documented,
                cite.joined(&file.at, saved, (line, line), [(label, label)]),
                vec![],
            ),
            None => claim(
                &rules::GUIDANCE,
                ProfileFocus::Guidance,
                subject,
                property(Property::GuidanceStatus, "unknown"),
                ClaimBasis::Unknown,
                vec![],
                vec![if saved.is_some() {
                    ClaimGap::NoSupportingEvidence
                } else {
                    ClaimGap::UnsupportedFormat
                }],
            ),
        };
        scan.push(Found {
            owner: owned[&file.at],
            related: scan.sharing(owned[&file.at]),
            claim,
        });
    }
    Ok(())
}

/// An identifier such as `REQ-12` at the start of a heading's text.
pub(super) fn requirement_id(heading: &str) -> Option<&str> {
    let end = heading
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(heading.len());
    let token = &heading[..end];
    let (prefix, number) = token.split_once('-')?;
    let valid = (2..=10).contains(&prefix.len())
        && prefix.starts_with(|c: char| c.is_ascii_uppercase())
        && prefix
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && (1..=6).contains(&number.len())
        && number.chars().all(|c| c.is_ascii_digit());
    valid.then_some(token)
}

/// The identifier a heading of `marker` characters starts with.
fn requirement_heading(line: &str, marker: char) -> Option<&str> {
    let heading = line.strip_prefix(marker)?.trim_start_matches(marker);
    requirement_id(heading.strip_prefix(' ')?.trim_start())
}

fn requirements(
    member: &Member<'_>,
    owned: &BTreeMap<Location, Owner>,
    cite: &Citer,
    scan: &mut Scan,
    work: &mut Work<'_>,
) -> Result<()> {
    let mut found = 0usize;
    let documents = member.files.iter().filter(|file| {
        matches!(
            extension(&file.at.path).as_str(),
            "md" | "markdown" | "adoc"
        )
    });
    'documents: for (reads, file) in documents.enumerate() {
        work.check()?;
        if reads == MAX_DOCUMENTS {
            scan.cut(&[ProfileFocus::Requirements]);
            break;
        }
        let saved = match work.read(member, &file.at, MAX_TEXT)? {
            Read::Text(saved) => saved,
            Read::Unreadable => {
                scan.partial.insert(ProfileFocus::Requirements);
                continue;
            }
            Read::Budget => {
                scan.cut(&[ProfileFocus::Requirements]);
                break;
            }
        };
        let asciidoc = extension(&file.at.path) == "adoc";
        let marker = if asciidoc { '=' } else { '#' };
        let mut checked = 0usize;
        for (index, line) in document_lines(&saved.text, asciidoc) {
            if index >= checked + LINES_PER_CHECK {
                checked = index;
                work.check()?;
            }
            let line = match line {
                Line::Prose(line) => line,
                Line::Hidden(line) => {
                    // It looks like a requirement and is not read as one.
                    if requirement_heading(line, marker).is_some() {
                        scan.partial.insert(ProfileFocus::Requirements);
                    }
                    continue;
                }
            };
            let Some(id) = requirement_heading(&line, marker) else {
                continue;
            };
            if found == MAX_REQUIREMENTS {
                scan.cut(&[ProfileFocus::Requirements]);
                break 'documents;
            }
            found += 1;
            let citation = cite.lines(&file.at, &saved, index + 1, index + 1);
            let part = Subject {
                kind: SubjectKind::DocumentPart,
                at: file.at.clone(),
                location: Some(citation.location.clone()),
                name: id.to_owned(),
            };
            let owner = owned[&file.at];
            scan.push(Found {
                owner,
                related: scan.sharing(owner),
                claim: claim(
                    &rules::REQUIREMENTS,
                    ProfileFocus::Requirements,
                    part,
                    property(Property::RequirementId, id),
                    ClaimBasis::Documented,
                    vec![citation],
                    vec![],
                ),
            });
        }
    }
    Ok(())
}

/// Office documents the index holds, each named by its path as a place to
/// look for requirements. No text is read, so none is claimed to be there and
/// no passage is cited: the subject's path is the lead. The section stays a
/// lower bound. A PDF is only that bound.
fn office(
    member: &Member<'_>,
    owned: &BTreeMap<Location, Owner>,
    scan: &mut Scan,
    work: &Work<'_>,
) -> Result<()> {
    let mut named = 0usize;
    for file in &member.files {
        work.check()?;
        let extension = extension(&file.at.path);
        let name = basename(&file.at.path);
        // `~$plan.docx` is the lock an editor keeps beside `plan.docx`.
        let document = OFFICE.contains(&extension.as_str()) && !name.starts_with("~$");
        if !document && extension != "pdf" {
            continue;
        }
        scan.partial.insert(ProfileFocus::Requirements);
        if !document {
            continue;
        }
        if named == MAX_DOCUMENTS {
            scan.cut(&[ProfileFocus::Requirements]);
            break;
        }
        named += 1;
        let owner = owned[&file.at];
        scan.push(Found {
            owner,
            related: scan.sharing(owner),
            claim: claim(
                &rules::OFFICE,
                ProfileFocus::Requirements,
                Subject {
                    kind: SubjectKind::File,
                    at: file.at.clone(),
                    location: None,
                    name: name.to_owned(),
                },
                property(Property::RequirementLocation, "uninspected"),
                ClaimBasis::Unknown,
                vec![],
                vec![ClaimGap::NoSupportingEvidence],
            ),
        });
    }
    Ok(())
}

/// Navigation aids whose build target is unknown: each directory anchor with
/// no component in or around it, and each admitted directory directly below
/// an anchor that no component covers.
fn layout(
    admits: &dyn Fn(&Location) -> bool,
    member: &Member<'_>,
    owned: &BTreeMap<Location, Owner>,
    scan: &mut Scan,
    work: &Work<'_>,
) -> Result<()> {
    let mut sink = Sink::new(scan);
    let outcome = layout_claims(admits, member, owned, scan, work, &mut sink);
    sink.settle(scan);
    outcome
}

fn layout_claims(
    admits: &dyn Fn(&Location) -> bool,
    member: &Member<'_>,
    owned: &BTreeMap<Location, Owner>,
    scan: &Scan,
    work: &Work<'_>,
    sink: &mut Sink,
) -> Result<()> {
    let overlaps = |scan: &Scan, place: &Location| {
        scan.components.iter().any(|c| {
            c.ecosystem != Ecosystem::Solution
                && c.dir.source_root_id == place.source_root_id
                && (within(&c.dir.path, &place.path) || within(&place.path, &c.dir.path))
        })
    };
    let unknown = |subject| {
        claim(
            &rules::LAYOUT,
            ProfileFocus::Locations,
            subject,
            property(Property::BuildTarget, "unknown"),
            ClaimBasis::Unknown,
            vec![],
            vec![ClaimGap::NoSupportingEvidence],
        )
    };
    for (folder_index, folder) in scan.folders.iter().enumerate() {
        work.check()?;
        if folder.kind != SubjectKind::File && !overlaps(scan, &folder.at) {
            sink.push(Found {
                owner: Owner::Folder(folder_index),
                related: Vec::new(),
                claim: unknown(folder.clone()),
            });
        }
    }
    // One pass over the files that folders own: the directories just below.
    let mut below: BTreeMap<Location, usize> = BTreeMap::new();
    for file in &member.files {
        work.check()?;
        let Some(Owner::Folder(folder_index)) = owned.get(&file.at).copied() else {
            continue;
        };
        let place = &scan.folders[folder_index];
        if place.kind == SubjectKind::File {
            continue;
        }
        let place = &place.at;
        let rest = if place.path.is_empty() {
            file.at.path.as_str()
        } else {
            &file.at.path[place.path.len() + 1..]
        };
        if let Some((child, _)) = rest.split_once('/') {
            let path = if place.path.is_empty() {
                child.to_owned()
            } else {
                format!("{}/{child}", place.path)
            };
            below.entry(at_path(place, &path)).or_insert(folder_index);
        }
    }
    for (place, folder_index) in below {
        work.check()?;
        if overlaps(scan, &place) || !admits(&place) {
            continue;
        }
        sink.push(Found {
            owner: Owner::Folder(folder_index),
            related: Vec::new(),
            claim: unknown(anchor_subject(member.name, &place, false)),
        });
    }
    Ok(())
}

/// The last check before any claim leaves the scan: every subject and
/// citation is admitted, a resolved target outside the selection becomes the
/// nameless `outside_selection`, and only admitted candidates are offered.
fn fence(admits: &dyn Fn(&Location) -> bool, scan: &mut Scan) {
    scan.found.retain_mut(|found| {
        let claim = &mut found.claim;
        if let Statement::Relation { target, .. } = &mut claim.statement {
            // Citations of other files support the target. Without all of
            // them the edge is not shown, only that it leads outside.
            let declaring = claim.citations.first().map(|citation| citation.at.clone());
            let withheld = matches!(target, RelationTarget::Resolved { subject }
            if !admits(&subject.at)
                || claim.citations.iter().any(|citation| {
                    declaring.as_ref() != Some(&citation.at) && !admits(&citation.at)
                }));
            if withheld {
                *target = RelationTarget::OutsideSelection {};
                claim
                    .citations
                    .retain(|citation| declaring.as_ref() == Some(&citation.at));
                if !claim.gaps.contains(&ClaimGap::OutsideSelection) {
                    claim.gaps.push(ClaimGap::OutsideSelection);
                }
            }
            if let RelationTarget::Unresolved { candidates, .. } = target {
                candidates.retain(|candidate| admits(&candidate.at));
            }
        }
        admits(&claim.subject.at)
            && claim
                .citations
                .iter()
                .chain(&claim.counterevidence)
                .all(|citation| admits(&citation.at))
    });
}

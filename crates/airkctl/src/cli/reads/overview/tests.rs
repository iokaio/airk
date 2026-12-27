// SPDX-License-Identifier: Apache-2.0
//! Overview text and Markdown from hand-written native replies. Every
//! expectation is written out in full from read contract section 8,
//! docs/drastically-simplify/project-profile.md, contract row 22 and the T09b
//! reviews; none is produced by the renderer under test. The printed
//! follow-up commands are split by test-side shell readers and parsed by the
//! real CLI parser, then compared with the request they must replay.
use super::super::super::{Cli, Command};
use super::{Asked, OverviewPage, Shell, Style, literal, locator, render, render_in};
use crate::cli::{printed::tests::words, reads::OverviewCommand};
use crate::contract::{
    literal::code,
    reads::{OverviewArgs, TypedOptions},
};
use airk_core::{
    DocumentLocation,
    evidence_report::{
        CoverageGap, CoverageState, EvidenceCitation, ReadStatus, SelectedMember, UnavailableCause,
    },
    index_freshness::{FolderFreshness, FreshnessCoverage, IndexFreshness},
    location::{ByteSpan, RegionLocation},
    location_selection::{Location, LocationArm, LocationMode, LocationSelector, LocationSet},
    project_profile::{
        CitedSource, Claim, ClaimBasis, ClaimGap, NextRead, PROFILE_SCHEMA, ProfileCandidate,
        ProfileFocus, ProfileReply, ProfileRequest, Property, Relation, RelationTarget, RuleRef,
        SectionTotal, Statement, Subject, SubjectKind,
    },
    result_page::ResultTotal,
    verification::SourceCheckState,
};
use clap::Parser;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{fmt::Debug, num::NonZeroU32};

// --- Hand-written identities ----------------------------------------------

fn hex(digit: char, length: usize) -> String {
    std::iter::repeat_n(digit, length).collect()
}

/// One indexed folder of the Payments examples.
#[derive(Clone, Copy)]
struct Folder {
    name: &'static str,
    index: char,
    root: char,
    revision: char,
    generation: u64,
}

const EXPORTER: Folder = Folder {
    name: "Exporter",
    index: '1',
    root: 'a',
    revision: 'e',
    generation: 3,
};
const SPECS: Folder = Folder {
    name: "Specs",
    index: '2',
    root: 'b',
    revision: 'd',
    generation: 5,
};
const IMPORTER: Folder = Folder {
    name: "Importer",
    index: '3',
    root: 'c',
    revision: 'f',
    generation: 2,
};

impl Folder {
    fn index_id(self) -> String {
        format!("idx_{}", hex(self.index, 32))
    }

    fn root_id(self) -> String {
        format!("src_{}", hex(self.root, 32))
    }

    fn rev(self) -> String {
        revision(self.revision, self.generation)
    }

    fn at(self, path: &str) -> Location {
        Location {
            index_id: self.index_id().parse().unwrap(),
            source_root_id: self.root_id().parse().unwrap(),
            path: path.into(),
        }
    }

    fn member(self) -> SelectedMember {
        SelectedMember {
            index_id: self.index_id().parse().unwrap(),
            name: self.name.into(),
            revision: self.rev().parse().unwrap(),
        }
    }
}

fn revision(digit: char, generation: u64) -> String {
    format!("airk-r1:{}:{generation}:{}", hex(digit, 32), hex(digit, 64))
}

fn hash(digit: char) -> String {
    hex(digit, 64)
}

// --- Hand-written native values -------------------------------------------

/// The value after an encode and a strict decode, so every fixture is one the
/// service could send.
fn wire<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: T) -> T {
    let decoded: T = serde_json::from_value(serde_json::to_value(&value).unwrap()).unwrap();
    assert_eq!(decoded, value);
    decoded
}

fn status(
    scope: &str,
    folders: &[Folder],
    exclude: Vec<Location>,
    gaps: Vec<CoverageGap>,
) -> ReadStatus {
    wire(ReadStatus {
        scope: scope.into(),
        members: folders.iter().map(|folder| folder.member()).collect(),
        selection: LocationSet {
            include: folders
                .iter()
                .map(|folder| LocationArm {
                    mode: LocationMode::Subtree,
                    at: folder.at(""),
                })
                .collect(),
            exclude,
        },
        coverage: if gaps.is_empty() {
            CoverageState::Complete
        } else {
            CoverageState::Partial
        },
        coverage_gaps: gaps,
        index_freshness: None,
        folders: Vec::new(),
    })
}

fn subject(kind: SubjectKind, at: Location, name: &str) -> Subject {
    Subject {
        kind,
        at,
        location: None,
        name: name.into(),
    }
}

fn exporter() -> Subject {
    subject(SubjectKind::Component, EXPORTER.at(""), "exporter")
}

fn lines(start: usize, end: usize) -> DocumentLocation {
    DocumentLocation::Lines { start, end }
}

fn cite(
    at: Location,
    location: DocumentLocation,
    revision: &str,
    digest: char,
) -> EvidenceCitation {
    EvidenceCitation {
        at,
        revision: revision.parse().unwrap(),
        content_hash: hash(digest).parse().unwrap(),
        location,
        cells: None,
    }
}

fn claim(
    section: ProfileFocus,
    subject: Subject,
    statement: Statement,
    basis: ClaimBasis,
    rule: &str,
    citations: Vec<EvidenceCitation>,
    gaps: Vec<ClaimGap>,
) -> Claim {
    Claim {
        section,
        subject,
        statement,
        basis,
        rule: RuleRef {
            id: rule.into(),
            version: NonZeroU32::new(1).unwrap(),
        },
        citations,
        counterevidence: Vec::new(),
        gaps,
    }
}

fn property(property: Property, value: &str) -> Statement {
    Statement::Property {
        property,
        value: value.into(),
    }
}

fn relation(relation: Relation, target: RelationTarget, condition: Option<&str>) -> Statement {
    Statement::Relation {
        relation,
        target,
        condition: condition.map(Into::into),
    }
}

fn exact(count: u64) -> ResultTotal {
    ResultTotal::Exact { count }
}

fn at_least(count: u64) -> ResultTotal {
    ResultTotal::AtLeast { count }
}

fn unknown() -> ResultTotal {
    ResultTotal::Unknown {}
}

fn section(section: ProfileFocus, shown: u32, total: ResultTotal) -> SectionTotal {
    SectionTotal {
        section,
        shown,
        total,
    }
}

fn next(focus: ProfileFocus, limit: usize) -> Option<NextRead> {
    Some(NextRead::Overview(ProfileRequest {
        component: None,
        active_path: None,
        focus: Some(focus),
        brief: false,
        limit,
    }))
}

/// The native next read of a missing component: the same read without it.
fn without_component() -> Option<NextRead> {
    Some(NextRead::Overview(ProfileRequest {
        component: None,
        active_path: None,
        focus: None,
        brief: false,
        limit: 8,
    }))
}

struct Reply {
    member_total: ResultTotal,
    subject: Option<Subject>,
    candidates: Vec<ProfileCandidate>,
    claims: Vec<Claim>,
    sections: Vec<SectionTotal>,
    verification: Vec<CitedSource>,
    next: Option<NextRead>,
}

impl Reply {
    fn new(member_total: ResultTotal) -> Self {
        Self {
            member_total,
            subject: None,
            candidates: Vec::new(),
            claims: Vec::new(),
            sections: Vec::new(),
            verification: Vec::new(),
            next: None,
        }
    }

    fn build(self) -> ProfileReply {
        wire(ProfileReply {
            schema: PROFILE_SCHEMA.into(),
            member_total: self.member_total,
            subject: self.subject,
            candidates: self.candidates,
            claims: self.claims,
            sections: self.sections,
            verification: self.verification,
            next: self.next,
        })
    }
}

/// The command line as clap parses it, after `airk overview`.
fn command(arguments: &[&str]) -> OverviewCommand {
    let line = ["airk", "overview"]
        .into_iter()
        .chain(arguments.iter().copied());
    match Cli::try_parse_from(line).unwrap().command {
        Command::Overview(command) => *command,
        _ => panic!("not an overview: {arguments:?}"),
    }
}

/// What `command` typed, for a service that it did not name.
fn typed(command: &OverviewCommand) -> TypedOptions {
    TypedOptions {
        scope: command.scope.clone(),
        timeout: command.output.timeout.clone(),
    }
}

fn shown(command: &OverviewCommand, page: &OverviewPage, style: Style, shell: Shell) -> String {
    let asked = Asked {
        args: &command.args,
        options: &typed(command),
        control: None,
    };
    render_in(&asked, page, style, shell)
}

/// Text and Markdown, with commands quoted for a POSIX shell.
fn both(
    command: &OverviewCommand,
    status: &ReadStatus,
    freshness: Option<IndexFreshness>,
    reply: &ProfileReply,
    continuation: Option<&str>,
) -> (String, String) {
    let status = ReadStatus {
        index_freshness: freshness,
        ..status.clone()
    };
    let page = OverviewPage {
        status: &status,
        reply,
        continuation,
    };
    (
        shown(command, &page, Style::Text, Shell::Posix),
        shown(command, &page, Style::Markdown, Shell::Posix),
    )
}

// --- Cases ----------------------------------------------------------------

#[test]
fn a_mixed_project_shows_every_claim_in_the_reply_order() {
    let status = status("group:Payments", &[EXPORTER, SPECS], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(2));
    reply.claims = vec![
        claim(
            ProfileFocus::Locations,
            subject(SubjectKind::Directory, SPECS.at("docs"), "docs"),
            property(Property::BuildTarget, "unknown"),
            ClaimBasis::Unknown,
            "layout-directories",
            Vec::new(),
            vec![ClaimGap::NoSupportingEvidence],
        ),
        claim(
            ProfileFocus::Stack,
            exporter(),
            property(Property::Language, "Rust"),
            ClaimBasis::Inferred,
            "stack-languages",
            vec![cite(
                EXPORTER.at("src/main.rs"),
                lines(1, 1),
                &EXPORTER.rev(),
                '2',
            )],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Components,
            exporter(),
            property(Property::BuildTarget, "src/main.rs"),
            ClaimBasis::Observed,
            "cargo-manifest",
            vec![cite(
                EXPORTER.at("Cargo.toml"),
                lines(7, 9),
                &EXPORTER.rev(),
                '1',
            )],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Requirements,
            subject(SubjectKind::Folder, SPECS.at(""), "Specs"),
            property(Property::RequirementId, "REQ-12"),
            ClaimBasis::Documented,
            "requirement-ids",
            vec![cite(
                SPECS.at("requirements.md"),
                lines(4, 4),
                &SPECS.rev(),
                '3',
            )],
            Vec::new(),
        ),
    ];
    reply.sections = vec![
        section(ProfileFocus::Locations, 1, exact(1)),
        section(ProfileFocus::Stack, 1, exact(3)),
        section(ProfileFocus::Components, 1, exact(1)),
        section(ProfileFocus::Interfaces, 0, unknown()),
        section(ProfileFocus::Dependencies, 0, exact(0)),
        section(ProfileFocus::Deployment, 0, unknown()),
        section(ProfileFocus::Tests, 0, at_least(0)),
        section(ProfileFocus::Guidance, 0, exact(0)),
        section(ProfileFocus::Requirements, 1, at_least(1)),
    ];
    reply.next = next(ProfileFocus::Stack, 8);
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["--in", "group:Payments"]),
        &status,
        Some(IndexFreshness::Current),
        &reply,
        None,
    );
    let (id_e, id_s) = (EXPORTER.index_id(), SPECS.index_id());
    let (rev_e, rev_s) = (EXPORTER.rev(), SPECS.rev());
    let (root_e, root_s) = (EXPORTER.root_id(), SPECS.root_id());
    let (h1, h2, h3) = (hash('1'), hash('2'), hash('3'));
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}; \"Specs\" {id_s} {rev_s}
Members     2 on this page of exactly 2
Roots       Exporter {root_e}; Specs {root_s}
Selection   Exporter:. (subtree); Specs:. (subtree)
Coverage    complete
Freshness   current

Locations (1 on this page)
  1. docs (directory at Specs:docs)
     build target: unknown
     unknown; rule layout-directories/1; gaps: no supporting evidence

Stack (1 on this page)
  2. exporter (component at Exporter:.)
     language: Rust
     inferred; rule stack-languages/1
     cites Exporter:src/main.rs:1

Components (1 on this page)
  3. exporter (component at Exporter:.)
     build target: src/main.rs
     observed; rule cargo-manifest/1
     cites Exporter:Cargo.toml:7-9

Requirements (1 on this page)
  4. Specs (folder at Specs:.)
     requirement ID: REQ-12
     documented; rule requirement-ids/1
     cites Specs:requirements.md:4

Sections
  Locations     1 of exactly 1
  Stack         1 of exactly 3 (2 not shown)
  Components    1 of exactly 1
  Interfaces    0 of an unknown total
  Dependencies  0 of exactly 0
  Deployment    0 of an unknown total
  Tests         0 of at least 0 (more may exist)
  Guidance      0 of exactly 0
  Requirements  1 of at least 1 (more may exist)

Checks      no source check ran at delivery

Cited files
  Exporter:src/main.rs  sha256 {h2}
  Exporter:Cargo.toml  sha256 {h1}
  Specs:requirements.md  sha256 {h3}

Next        airk overview --focus stack --in group:Payments
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`; `Specs` `{id_s}` `{rev_s}`
- Members: 2 on this page of exactly 2
- Roots: `Exporter` `{root_e}`; `Specs` `{root_s}`
- Selection: `Exporter:.` (subtree); `Specs:.` (subtree)
- Coverage: complete
- Freshness: current

#### Locations (1 on this page)

**Claim 1.** `docs` (directory at `Specs:docs`)

- build target: `unknown`
- unknown; rule `layout-directories/1`; gaps: no supporting evidence

#### Stack (1 on this page)

**Claim 2.** `exporter` (component at `Exporter:.`)

- language: `Rust`
- inferred; rule `stack-languages/1`
- cites `Exporter:src/main.rs:1`

#### Components (1 on this page)

**Claim 3.** `exporter` (component at `Exporter:.`)

- build target: `src/main.rs`
- observed; rule `cargo-manifest/1`
- cites `Exporter:Cargo.toml:7-9`

#### Requirements (1 on this page)

**Claim 4.** `Specs` (folder at `Specs:.`)

- requirement ID: `REQ-12`
- documented; rule `requirement-ids/1`
- cites `Specs:requirements.md:4`

#### Sections

- Locations: 1 of exactly 1
- Stack: 1 of exactly 3 (2 not shown)
- Components: 1 of exactly 1
- Interfaces: 0 of an unknown total
- Dependencies: 0 of exactly 0
- Deployment: 0 of an unknown total
- Tests: 0 of at least 0 (more may exist)
- Guidance: 0 of exactly 0
- Requirements: 1 of at least 1 (more may exist)

- Checks: no source check ran at delivery

#### Cited files

- `Exporter:src/main.rs`: sha256 `{h2}`
- `Exporter:Cargo.toml`: sha256 `{h1}`
- `Specs:requirements.md`: sha256 `{h3}`

- Next: `airk overview --focus stack --in group:Payments`
"
        )
    );
}

#[test]
fn a_focused_section_shows_its_omissions_and_the_way_back() {
    let status = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(1));
    reply.subject = Some(exporter());
    reply.claims = vec![
        claim(
            ProfileFocus::Dependencies,
            exporter(),
            relation(
                Relation::DependsOn,
                RelationTarget::Unresolved {
                    written: "serde".into(),
                    candidates: Vec::new(),
                },
                None,
            ),
            ClaimBasis::Observed,
            "cargo-manifest",
            vec![cite(
                EXPORTER.at("Cargo.toml"),
                lines(12, 12),
                &EXPORTER.rev(),
                '1',
            )],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Dependencies,
            exporter(),
            relation(
                Relation::DependsOn,
                RelationTarget::Resolved {
                    subject: subject(
                        SubjectKind::Component,
                        EXPORTER.at("crates/csv-core"),
                        "csv-core",
                    ),
                },
                None,
            ),
            ClaimBasis::Observed,
            "cargo-manifest",
            vec![
                cite(
                    EXPORTER.at("Cargo.toml"),
                    lines(13, 13),
                    &EXPORTER.rev(),
                    '1',
                ),
                cite(
                    EXPORTER.at("crates/csv-core/Cargo.toml"),
                    lines(2, 2),
                    &EXPORTER.rev(),
                    '4',
                ),
            ],
            Vec::new(),
        ),
    ];
    reply.sections = vec![section(ProfileFocus::Dependencies, 2, exact(5))];
    reply.verification = vec![
        CitedSource {
            at: EXPORTER.at("Cargo.toml"),
            check: SourceCheckState::Matched,
        },
        CitedSource {
            at: EXPORTER.at("crates/csv-core/Cargo.toml"),
            check: SourceCheckState::Mismatch,
        },
    ];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&[
            "exporter",
            "--in",
            "group:Payments",
            "--focus",
            "dependencies",
        ]),
        &status,
        None,
        &reply,
        Some("p_7Bk2"),
    );
    let id_e = EXPORTER.index_id();
    let rev_e = EXPORTER.rev();
    let root_e = EXPORTER.root_id();
    let (h1, h4) = (hash('1'), hash('4'));
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}
Members     1 on this page of exactly 1
Roots       Exporter {root_e}
Selection   Exporter:. (subtree)
Coverage    complete
Component   exporter (component at Exporter:.)
Focus       dependencies

Dependencies (2 on this page)
  1. exporter (component at Exporter:.)
     depends on \"serde\" (unresolved)
     observed; rule cargo-manifest/1
     cites Exporter:Cargo.toml:12
  2. exporter (component at Exporter:.)
     depends on csv-core (component at Exporter:crates/csv-core)
     observed; rule cargo-manifest/1
     cites Exporter:Cargo.toml:13
     cites Exporter:crates/csv-core/Cargo.toml:2

Sections
  Dependencies  2 of exactly 5 (3 not shown)

Source checks at delivery (separate from the claims)
  Exporter:Cargo.toml  matched
  Exporter:crates/csv-core/Cargo.toml  changed since indexing

Cited files
  Exporter:Cargo.toml  sha256 {h1}
  Exporter:crates/csv-core/Cargo.toml  sha256 {h4}

Back        airk overview exporter --in group:Payments
More        airk overview exporter --focus dependencies --in group:Payments --continue p_7Bk2
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`
- Members: 1 on this page of exactly 1
- Roots: `Exporter` `{root_e}`
- Selection: `Exporter:.` (subtree)
- Coverage: complete
- Component: `exporter` (component at `Exporter:.`)
- Focus: dependencies

#### Dependencies (2 on this page)

**Claim 1.** `exporter` (component at `Exporter:.`)

- depends on `serde` (unresolved)
- observed; rule `cargo-manifest/1`
- cites `Exporter:Cargo.toml:12`

**Claim 2.** `exporter` (component at `Exporter:.`)

- depends on `csv-core` (component at `Exporter:crates/csv-core`)
- observed; rule `cargo-manifest/1`
- cites `Exporter:Cargo.toml:13`
- cites `Exporter:crates/csv-core/Cargo.toml:2`

#### Sections

- Dependencies: 2 of exactly 5 (3 not shown)

#### Source checks at delivery (separate from the claims)

- `Exporter:Cargo.toml`: matched
- `Exporter:crates/csv-core/Cargo.toml`: changed since indexing

#### Cited files

- `Exporter:Cargo.toml`: sha256 `{h1}`
- `Exporter:crates/csv-core/Cargo.toml`: sha256 `{h4}`

- Back: `airk overview exporter --in group:Payments`
- More: `airk overview exporter --focus dependencies --in group:Payments --continue p_7Bk2`
"
        )
    );
}

#[test]
fn an_ambiguous_component_lists_its_candidates_at_their_original_locators() {
    let status = status(
        "group:Payments",
        &[EXPORTER, IMPORTER],
        Vec::new(),
        Vec::new(),
    );
    let mut reply = Reply::new(exact(2));
    reply.candidates = vec![
        ProfileCandidate {
            subject: subject(SubjectKind::Component, EXPORTER.at("crates/core"), "core"),
            citation: cite(
                EXPORTER.at("crates/core/Cargo.toml"),
                lines(1, 3),
                &EXPORTER.rev(),
                '5',
            ),
        },
        ProfileCandidate {
            subject: subject(SubjectKind::Component, IMPORTER.at("core"), "core"),
            citation: cite(
                IMPORTER.at("core/package.json"),
                lines(2, 2),
                &IMPORTER.rev(),
                '6',
            ),
        },
    ];
    reply.sections = vec![section(ProfileFocus::Components, 2, exact(2))];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["core", "--in", "group:Payments"]),
        &status,
        None,
        &reply,
        None,
    );
    let (id_e, id_i) = (EXPORTER.index_id(), IMPORTER.index_id());
    let (rev_e, rev_i) = (EXPORTER.rev(), IMPORTER.rev());
    let (root_e, root_i) = (EXPORTER.root_id(), IMPORTER.root_id());
    let (h5, h6) = (hash('5'), hash('6'));
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}; \"Importer\" {id_i} {rev_i}
Members     2 on this page of exactly 2
Roots       Exporter {root_e}; Importer {root_i}
Selection   Exporter:. (subtree); Importer:. (subtree)
Coverage    complete
Component   \"core\" is ambiguous: it names exactly 2 authorized components; the candidates on this page are below

Candidates (2 of exactly 2, in the reply's order)
  1. core (component at Exporter:crates/core)
     declared at Exporter:crates/core/Cargo.toml:1-3
  2. core (component at Importer:core)
     declared at Importer:core/package.json:2

Choose      run the overview again with --at FOLDER:PATH inside the candidate you mean

Sections
  Components    2 of exactly 2

Checks      no source check ran at delivery

Cited files
  Exporter:crates/core/Cargo.toml  sha256 {h5}
  Importer:core/package.json  sha256 {h6}
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`; `Importer` `{id_i}` `{rev_i}`
- Members: 2 on this page of exactly 2
- Roots: `Exporter` `{root_e}`; `Importer` `{root_i}`
- Selection: `Exporter:.` (subtree); `Importer:.` (subtree)
- Coverage: complete
- Component: `core` is ambiguous: it names exactly 2 authorized components; the candidates on this page are below

#### Candidates (2 of exactly 2, in the reply's order)

**Candidate 1.** `core` (component at `Exporter:crates/core`)

- declared at `Exporter:crates/core/Cargo.toml:1-3`

**Candidate 2.** `core` (component at `Importer:core`)

- declared at `Importer:core/package.json:2`

- Choose: run the overview again with `--at FOLDER:PATH` inside the candidate you mean

#### Sections

- Components: 2 of exactly 2

- Checks: no source check ran at delivery

#### Cited files

- `Exporter:crates/core/Cargo.toml`: sha256 `{h5}`
- `Importer:core/package.json`: sha256 `{h6}`
"
        )
    );
}

/// The native ambiguous outcome counts every match but shows only the
/// candidates in this member page and byte budget, so a page can show none.
/// It stays ambiguous, keeps its total and continuation, and is never called
/// missing.
#[test]
fn an_ambiguous_page_without_visible_candidates_stays_ambiguous() {
    // Exactly two matches, none in this member page; the next page continues.
    let paged = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(2));
    reply.sections = vec![section(ProfileFocus::Components, 0, exact(2))];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["core", "--in", "group:Payments"]),
        &paged,
        None,
        &reply,
        Some("p_3"),
    );
    let id_e = EXPORTER.index_id();
    let rev_e = EXPORTER.rev();
    let root_e = EXPORTER.root_id();
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}
Members     1 on this page of exactly 2
Roots       Exporter {root_e}
Selection   Exporter:. (subtree)
Coverage    complete
Component   \"core\" is ambiguous: it names exactly 2 authorized components; this page shows none of them

Claims      none on this page

Sections
  Components    0 of exactly 2 (2 not shown)

Checks      no source check ran at delivery

More        airk overview core --in group:Payments --continue p_3
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`
- Members: 1 on this page of exactly 2
- Roots: `Exporter` `{root_e}`
- Selection: `Exporter:.` (subtree)
- Coverage: complete
- Component: `core` is ambiguous: it names exactly 2 authorized components; this page shows none of them

- Claims: none on this page

#### Sections

- Components: 0 of exactly 2 (2 not shown)

- Checks: no source check ran at delivery

- More: `airk overview core --in group:Payments --continue p_3`
"
        )
    );

    // A lower bound: at least two matches, none visible, no continuation.
    let partial = status(
        "group:Payments",
        &[EXPORTER],
        Vec::new(),
        vec![CoverageGap::TimeBudget {}],
    );
    let mut reply = Reply::new(at_least(1));
    reply.sections = vec![section(ProfileFocus::Components, 0, at_least(2))];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["core", "--in", "group:Payments"]),
        &partial,
        None,
        &reply,
        None,
    );
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}
Members     1 on this page of at least 1
Roots       Exporter {root_e}
Selection   Exporter:. (subtree)
Coverage    partial: time limit reached
Component   \"core\" is ambiguous: it names at least 2 authorized components; this page shows none of them

Claims      none on this page

Sections
  Components    0 of at least 2 (at least 2 not shown)

Checks      no source check ran at delivery
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`
- Members: 1 on this page of at least 1
- Roots: `Exporter` `{root_e}`
- Selection: `Exporter:.` (subtree)
- Coverage: partial: time limit reached
- Component: `core` is ambiguous: it names at least 2 authorized components; this page shows none of them

- Claims: none on this page

#### Sections

- Components: 0 of at least 2 (at least 2 not shown)

- Checks: no source check ran at delivery
"
        )
    );
}

#[test]
fn a_missing_component_says_so_and_offers_the_native_way_back() {
    let status = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(1));
    reply.sections = vec![section(ProfileFocus::Components, 0, exact(0))];
    reply.next = without_component();
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["Billing", "--in", "group:Payments"]),
        &status,
        None,
        &reply,
        None,
    );
    let id_e = EXPORTER.index_id();
    let rev_e = EXPORTER.rev();
    let root_e = EXPORTER.root_id();
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}
Members     1 on this page of exactly 1
Roots       Exporter {root_e}
Selection   Exporter:. (subtree)
Coverage    complete
Component   \"Billing\" names no authorized component

Claims      none on this page

Sections
  Components    0 of exactly 0

Checks      no source check ran at delivery

Next        airk overview --in group:Payments
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`
- Members: 1 on this page of exactly 1
- Roots: `Exporter` `{root_e}`
- Selection: `Exporter:.` (subtree)
- Coverage: complete
- Component: `Billing` names no authorized component

- Claims: none on this page

#### Sections

- Components: 0 of exactly 0

- Checks: no source check ran at delivery

- Next: `airk overview --in group:Payments`
"
        )
    );

    // An unavailable folder leaves Components a lower bound, so the name may
    // still exist in evidence that was not read. The gap names a folder that
    // is not in the list by its index ID.
    let partial = self::status(
        "group:Payments",
        &[EXPORTER],
        Vec::new(),
        vec![CoverageGap::MemberUnavailable {
            index_id: SPECS.index_id().parse().unwrap(),
            cause: None,
        }],
    );
    let mut reply = Reply::new(at_least(1));
    reply.sections = vec![section(ProfileFocus::Components, 0, at_least(0))];
    reply.next = without_component();
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["Billing", "--in", "group:Payments"]),
        &partial,
        None,
        &reply,
        None,
    );
    let specs = SPECS.index_id();
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}
Members     1 on this page of at least 1
Roots       Exporter {root_e}
Selection   Exporter:. (subtree)
Coverage    partial: {specs} unavailable
Component   \"Billing\" names no component in the evidence read

Claims      none on this page

Sections
  Components    0 of at least 0 (more may exist)

Checks      no source check ran at delivery

Next        airk overview --in group:Payments
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`
- Members: 1 on this page of at least 1
- Roots: `Exporter` `{root_e}`
- Selection: `Exporter:.` (subtree)
- Coverage: partial: `{specs}` unavailable
- Component: `Billing` names no component in the evidence read

- Claims: none on this page

#### Sections

- Components: 0 of at least 0 (more may exist)

- Checks: no source check ran at delivery

- Next: `airk overview --in group:Payments`
"
        )
    );
}

#[test]
fn the_active_path_names_its_component_and_an_outside_target_stays_unnamed() {
    let status = status(
        "folder:Exporter",
        &[EXPORTER],
        vec![EXPORTER.at("shared")],
        Vec::new(),
    );
    let mut reply = Reply::new(exact(1));
    reply.subject = Some(exporter());
    reply.claims = vec![claim(
        ProfileFocus::Dependencies,
        exporter(),
        relation(
            Relation::DependsOn,
            RelationTarget::OutsideSelection {},
            None,
        ),
        ClaimBasis::Observed,
        "cargo-manifest",
        vec![cite(
            EXPORTER.at("Cargo.toml"),
            lines(14, 14),
            &EXPORTER.rev(),
            '1',
        )],
        vec![ClaimGap::OutsideSelection],
    )];
    reply.sections = vec![section(ProfileFocus::Dependencies, 1, exact(1))];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&[
            "--at",
            "src/csv.rs",
            "--in",
            "Exporter",
            "--exclude-path",
            "shared",
            "--focus",
            "dependencies",
        ]),
        &status,
        None,
        &reply,
        None,
    );
    let id_e = EXPORTER.index_id();
    let rev_e = EXPORTER.rev();
    let root_e = EXPORTER.root_id();
    let h1 = hash('1');
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       folder:Exporter
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}
Members     1 on this page of exactly 1
Roots       Exporter {root_e}
Selection   Exporter:. (subtree); excluding Exporter:shared
Coverage    complete
Active path src/csv.rs, centered on exporter (component at Exporter:.)
Focus       dependencies

Dependencies (1 on this page)
  1. exporter (component at Exporter:.)
     depends on a target outside the selection (not named)
     observed; rule cargo-manifest/1; gaps: outside the selection
     cites Exporter:Cargo.toml:14

Sections
  Dependencies  1 of exactly 1

Checks      no source check ran at delivery

Cited files
  Exporter:Cargo.toml  sha256 {h1}

Back        airk overview --at src/csv.rs --in Exporter --exclude-path shared
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `folder:Exporter`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`
- Members: 1 on this page of exactly 1
- Roots: `Exporter` `{root_e}`
- Selection: `Exporter:.` (subtree); excluding `Exporter:shared`
- Coverage: complete
- Active path: `src/csv.rs`, centered on `exporter` (component at `Exporter:.`)
- Focus: dependencies

#### Dependencies (1 on this page)

**Claim 1.** `exporter` (component at `Exporter:.`)

- depends on a target outside the selection (not named)
- observed; rule `cargo-manifest/1`; gaps: outside the selection
- cites `Exporter:Cargo.toml:14`

#### Sections

- Dependencies: 1 of exactly 1

- Checks: no source check ran at delivery

#### Cited files

- `Exporter:Cargo.toml`: sha256 `{h1}`

- Back: `airk overview --at src/csv.rs --in Exporter --exclude-path shared`
"
        )
    );
}

#[test]
fn a_conditional_edge_keeps_its_written_condition_and_candidates() {
    let status = status(
        "group:Payments",
        &[EXPORTER, IMPORTER],
        Vec::new(),
        Vec::new(),
    );
    let mut reply = Reply::new(exact(2));
    reply.subject = Some(exporter());
    reply.claims = vec![
        claim(
            ProfileFocus::Dependencies,
            exporter(),
            relation(
                Relation::DependsOn,
                RelationTarget::Unresolved {
                    written: "core".into(),
                    candidates: vec![
                        subject(SubjectKind::Component, EXPORTER.at("crates/core"), "core"),
                        subject(SubjectKind::Component, IMPORTER.at("core"), "core"),
                    ],
                },
                Some("cfg(windows)"),
            ),
            ClaimBasis::Observed,
            "cargo-manifest",
            vec![cite(
                EXPORTER.at("Cargo.toml"),
                lines(20, 20),
                &EXPORTER.rev(),
                '1',
            )],
            vec![ClaimGap::Ambiguous],
        ),
        claim(
            ProfileFocus::Dependencies,
            exporter(),
            relation(
                Relation::DependsOn,
                RelationTarget::Resolved {
                    subject: subject(
                        SubjectKind::Component,
                        EXPORTER.at("crates/csv-core"),
                        "csv-core",
                    ),
                },
                Some("(target.'cfg(windows)'.dependencies) and optional"),
            ),
            ClaimBasis::Observed,
            "cargo-manifest",
            vec![
                cite(
                    EXPORTER.at("Cargo.toml"),
                    lines(21, 21),
                    &EXPORTER.rev(),
                    '1',
                ),
                cite(
                    EXPORTER.at("crates/csv-core/Cargo.toml"),
                    lines(2, 2),
                    &EXPORTER.rev(),
                    '4',
                ),
            ],
            Vec::new(),
        ),
    ];
    reply.sections = vec![section(ProfileFocus::Dependencies, 2, exact(2))];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&[
            "exporter",
            "--in",
            "group:Payments",
            "--focus",
            "dependencies",
        ]),
        &status,
        None,
        &reply,
        None,
    );
    let (id_e, id_i) = (EXPORTER.index_id(), IMPORTER.index_id());
    let (rev_e, rev_i) = (EXPORTER.rev(), IMPORTER.rev());
    let (root_e, root_i) = (EXPORTER.root_id(), IMPORTER.root_id());
    let (h1, h4) = (hash('1'), hash('4'));
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}; \"Importer\" {id_i} {rev_i}
Members     2 on this page of exactly 2
Roots       Exporter {root_e}; Importer {root_i}
Selection   Exporter:. (subtree); Importer:. (subtree)
Coverage    complete
Component   exporter (component at Exporter:.)
Focus       dependencies

Dependencies (2 on this page)
  1. exporter (component at Exporter:.)
     depends on \"core\" (unresolved)
     could be core (component at Exporter:crates/core)
     could be core (component at Importer:core)
     condition: cfg(windows)
     observed; rule cargo-manifest/1; gaps: ambiguous
     cites Exporter:Cargo.toml:20
  2. exporter (component at Exporter:.)
     depends on csv-core (component at Exporter:crates/csv-core)
     condition: (target.'cfg(windows)'.dependencies) and optional
     observed; rule cargo-manifest/1
     cites Exporter:Cargo.toml:21
     cites Exporter:crates/csv-core/Cargo.toml:2

Sections
  Dependencies  2 of exactly 2

Checks      no source check ran at delivery

Cited files
  Exporter:Cargo.toml  sha256 {h1}
  Exporter:crates/csv-core/Cargo.toml  sha256 {h4}

Back        airk overview exporter --in group:Payments
"
        )
    );
    // The Markdown keeps the condition whole inside one code span.
    assert!(
        markdown.contains("\n- condition: `(target.'cfg(windows)'.dependencies) and optional`\n"),
        "{markdown}"
    );
    assert!(
        markdown.contains("\n- condition: `cfg(windows)`\n"),
        "{markdown}"
    );
}

#[test]
fn a_briefing_shows_its_member_page_and_a_lower_bound_never_continues() {
    // The first member page of two, with an exact total.
    let paged = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(2));
    reply.claims = vec![
        claim(
            ProfileFocus::Components,
            exporter(),
            property(Property::BuildTarget, "src/main.rs"),
            ClaimBasis::Observed,
            "cargo-manifest",
            vec![cite(
                EXPORTER.at("Cargo.toml"),
                lines(7, 9),
                &EXPORTER.rev(),
                '1',
            )],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Tests,
            exporter(),
            property(Property::TestCommand, "cargo test -p {package}"),
            ClaimBasis::Inferred,
            "tests-catalog",
            vec![cite(
                EXPORTER.at("Cargo.toml"),
                lines(1, 1),
                &EXPORTER.rev(),
                '1',
            )],
            Vec::new(),
        ),
    ];
    reply.sections = vec![
        section(ProfileFocus::Locations, 0, exact(1)),
        section(ProfileFocus::Stack, 0, exact(1)),
        section(ProfileFocus::Components, 1, exact(1)),
        section(ProfileFocus::Interfaces, 0, unknown()),
        section(ProfileFocus::Dependencies, 0, exact(4)),
        section(ProfileFocus::Deployment, 0, unknown()),
        section(ProfileFocus::Tests, 1, exact(1)),
        section(ProfileFocus::Guidance, 0, exact(0)),
        section(ProfileFocus::Requirements, 0, exact(0)),
    ];
    reply.verification = vec![CitedSource {
        at: EXPORTER.at("Cargo.toml"),
        check: SourceCheckState::Matched,
    }];
    reply.next = next(ProfileFocus::Locations, 8);
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["--brief", "--in", "group:Payments"]),
        &paged,
        Some(IndexFreshness::Current),
        &reply,
        Some("p_12"),
    );
    let id_e = EXPORTER.index_id();
    let rev_e = EXPORTER.rev();
    let root_e = EXPORTER.root_id();
    let h1 = hash('1');
    assert_eq!(
        text,
        format!(
            "\
AIRK briefing
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}
Members     1 on this page of exactly 2
Roots       Exporter {root_e}
Selection   Exporter:. (subtree)
Coverage    complete
Freshness   current

Components (1 on this page)
  1. exporter (component at Exporter:.)
     build target: src/main.rs
     observed; rule cargo-manifest/1
     cites Exporter:Cargo.toml:7-9

Tests (1 on this page)
  2. exporter (component at Exporter:.)
     test command: cargo test -p {{package}}
     inferred; rule tests-catalog/1
     cites Exporter:Cargo.toml:1

Sections
  Locations     0 of exactly 1 (1 not shown)
  Stack         0 of exactly 1 (1 not shown)
  Components    1 of exactly 1
  Interfaces    0 of an unknown total
  Dependencies  0 of exactly 4 (4 not shown)
  Deployment    0 of an unknown total
  Tests         1 of exactly 1
  Guidance      0 of exactly 0
  Requirements  0 of exactly 0

Source checks at delivery (separate from the claims)
  Exporter:Cargo.toml  matched

Cited files
  Exporter:Cargo.toml  sha256 {h1}

Next        airk overview --focus locations --in group:Payments
More        airk overview --brief --in group:Payments --continue p_12
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK briefing

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`
- Members: 1 on this page of exactly 2
- Roots: `Exporter` `{root_e}`
- Selection: `Exporter:.` (subtree)
- Coverage: complete
- Freshness: current

#### Components (1 on this page)

**Claim 1.** `exporter` (component at `Exporter:.`)

- build target: `src/main.rs`
- observed; rule `cargo-manifest/1`
- cites `Exporter:Cargo.toml:7-9`

#### Tests (1 on this page)

**Claim 2.** `exporter` (component at `Exporter:.`)

- test command: `cargo test -p {{package}}`
- inferred; rule `tests-catalog/1`
- cites `Exporter:Cargo.toml:1`

#### Sections

- Locations: 0 of exactly 1 (1 not shown)
- Stack: 0 of exactly 1 (1 not shown)
- Components: 1 of exactly 1
- Interfaces: 0 of an unknown total
- Dependencies: 0 of exactly 4 (4 not shown)
- Deployment: 0 of an unknown total
- Tests: 1 of exactly 1
- Guidance: 0 of exactly 0
- Requirements: 0 of exactly 0

#### Source checks at delivery (separate from the claims)

- `Exporter:Cargo.toml`: matched

#### Cited files

- `Exporter:Cargo.toml`: sha256 `{h1}`

- Next: `airk overview --focus locations --in group:Payments`
- More: `airk overview --brief --in group:Payments --continue p_12`
"
        )
    );

    // A lower bound: the inventory is incomplete, so the native page offers
    // no member continuation and the text offers none either.
    let partial = status(
        "group:Payments",
        &[EXPORTER],
        Vec::new(),
        vec![CoverageGap::TimeBudget {}],
    );
    let mut reply = Reply::new(at_least(2));
    reply.claims = vec![claim(
        ProfileFocus::Components,
        exporter(),
        property(Property::BuildTarget, "src/main.rs"),
        ClaimBasis::Observed,
        "cargo-manifest",
        vec![cite(
            EXPORTER.at("Cargo.toml"),
            lines(7, 9),
            &EXPORTER.rev(),
            '1',
        )],
        Vec::new(),
    )];
    reply.sections = vec![section(ProfileFocus::Components, 1, at_least(1))];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["--brief", "--focus", "components", "--in", "group:Payments"]),
        &partial,
        None,
        &reply,
        None,
    );
    assert_eq!(
        text,
        format!(
            "\
AIRK briefing
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}
Members     1 on this page of at least 2
Roots       Exporter {root_e}
Selection   Exporter:. (subtree)
Coverage    partial: time limit reached
Focus       components

Components (1 on this page)
  1. exporter (component at Exporter:.)
     build target: src/main.rs
     observed; rule cargo-manifest/1
     cites Exporter:Cargo.toml:7-9

Sections
  Components    1 of at least 1 (more may exist)

Checks      no source check ran at delivery

Cited files
  Exporter:Cargo.toml  sha256 {h1}

Back        airk overview --brief --in group:Payments
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK briefing

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`
- Members: 1 on this page of at least 2
- Roots: `Exporter` `{root_e}`
- Selection: `Exporter:.` (subtree)
- Coverage: partial: time limit reached
- Focus: components

#### Components (1 on this page)

**Claim 1.** `exporter` (component at `Exporter:.`)

- build target: `src/main.rs`
- observed; rule `cargo-manifest/1`
- cites `Exporter:Cargo.toml:7-9`

#### Sections

- Components: 1 of at least 1 (more may exist)

- Checks: no source check ran at delivery

#### Cited files

- `Exporter:Cargo.toml`: sha256 `{h1}`

- Back: `airk overview --brief --in group:Payments`
"
        )
    );
}

#[test]
fn gaps_counterevidence_and_source_checks_stay_apart_from_the_claims() {
    let status = status(
        "group:Payments",
        &[EXPORTER, SPECS],
        Vec::new(),
        vec![
            CoverageGap::RepositoryUncertain {
                at: EXPORTER.at("vendor/lib"),
            },
            CoverageGap::ExtractionFailed {
                index_id: SPECS.index_id().parse().unwrap(),
                files: 2,
            },
            CoverageGap::UnsupportedFormat {
                index_id: SPECS.index_id().parse().unwrap(),
                files: Some(1),
            },
            CoverageGap::SizeBudget {},
        ],
    );
    let old = revision('d', 4);
    let mut workbook = cite(
        SPECS.at("Payments.xlsx"),
        DocumentLocation::WorksheetRow {
            sheet: "Payouts".into(),
            row: 18,
        },
        &old,
        '7',
    );
    workbook.cells = Some("D18".into());
    let mut requirement = claim(
        ProfileFocus::Requirements,
        subject(SubjectKind::Folder, SPECS.at(""), "Specs"),
        property(Property::RequirementId, "PAY-1047"),
        ClaimBasis::Documented,
        "requirement-ids",
        vec![workbook],
        Vec::new(),
    );
    requirement.counterevidence = vec![cite(
        SPECS.at("notes.docx"),
        DocumentLocation::Block { number: 3 },
        &SPECS.rev(),
        '8',
    )];
    let mut reply = Reply::new(exact(2));
    reply.claims = vec![
        requirement,
        claim(
            ProfileFocus::Tests,
            exporter(),
            relation(
                Relation::Tests,
                RelationTarget::Unresolved {
                    written: "settlement_date".into(),
                    candidates: Vec::new(),
                },
                None,
            ),
            ClaimBasis::Unknown,
            "tests-catalog",
            Vec::new(),
            vec![ClaimGap::NoSupportingEvidence, ClaimGap::Budget],
        ),
    ];
    reply.sections = vec![
        section(ProfileFocus::Tests, 1, at_least(1)),
        section(ProfileFocus::Requirements, 1, exact(3)),
    ];
    reply.verification = vec![
        CitedSource {
            at: SPECS.at("Payments.xlsx"),
            check: SourceCheckState::ChangedDuringCheck,
        },
        CitedSource {
            at: SPECS.at("notes.docx"),
            check: SourceCheckState::Missing,
        },
    ];
    // The command line has no limit option, so a native limit of 4 cannot be
    // replayed as a command.
    reply.next = next(ProfileFocus::Requirements, 4);
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["--in", "group:Payments", "--strict", "--max-bytes", "20000"]),
        &status,
        Some(IndexFreshness::ChangesDetected),
        &reply,
        None,
    );
    let (id_e, id_s) = (EXPORTER.index_id(), SPECS.index_id());
    let (rev_e, rev_s) = (EXPORTER.rev(), SPECS.rev());
    let (root_e, root_s) = (EXPORTER.root_id(), SPECS.root_id());
    let (h7, h8) = (hash('7'), hash('8'));
    let request = json!({
        "next": {
            "op": "overview",
            "input": {"focus": "requirements", "brief": false, "limit": 4},
        },
        "controls": {"strict": true, "max_bytes": 20000},
        "in": "group:Payments",
        "path": [],
        "repo": [],
        "exclude_path": [],
        "timeout": null,
    });
    let request = serde_json::to_string(&request).unwrap();
    assert_eq!(
        text,
        format!(
            "\
AIRK overview
Scope       group:Payments
Schema      airk.profile/1
Folders     \"Exporter\" {id_e} {rev_e}; \"Specs\" {id_s} {rev_s}
Members     2 on this page of exactly 2
Roots       Exporter {root_e}; Specs {root_s}
Selection   Exporter:. (subtree); Specs:. (subtree)
Coverage    partial: uncertain repository boundary at Exporter:vendor/lib; 2 files not extracted in Specs; 1 file in unsupported formats in Specs; size limit reached
Freshness   changes detected

Tests (1 on this page)
  2. exporter (component at Exporter:.)
     tests \"settlement_date\" (unresolved)
     unknown; rule tests-catalog/1; gaps: no supporting evidence, budget

Requirements (1 on this page)
  1. Specs (folder at Specs:.)
     requirement ID: PAY-1047
     documented; rule requirement-ids/1
     cites Specs:Payments.xlsx sheet \"Payouts\" row 18 cells D18
     disputed by Specs:notes.docx block 3

Sections
  Tests         1 of at least 1 (more may exist)
  Requirements  1 of exactly 3 (2 not shown)

Source checks at delivery (separate from the claims)
  Specs:Payments.xlsx  changed during the check
  Specs:notes.docx  missing

Cited files
  Specs:Payments.xlsx  sha256 {h7} revision {old}
  Specs:notes.docx  sha256 {h8}

Next        no command can replay this request (the command line cannot set a limit of 4 claims per section); the complete request is {request}
"
        )
    );
    assert_eq!(
        markdown,
        format!(
            "\
### AIRK overview

- Scope: `group:Payments`
- Schema: `airk.profile/1`
- Folders: `Exporter` `{id_e}` `{rev_e}`; `Specs` `{id_s}` `{rev_s}`
- Members: 2 on this page of exactly 2
- Roots: `Exporter` `{root_e}`; `Specs` `{root_s}`
- Selection: `Exporter:.` (subtree); `Specs:.` (subtree)
- Coverage: partial: uncertain repository boundary at `Exporter:vendor/lib`; 2 files not extracted in `Specs`; 1 file in unsupported formats in `Specs`; size limit reached
- Freshness: changes detected

#### Tests (1 on this page)

**Claim 2.** `exporter` (component at `Exporter:.`)

- tests `settlement_date` (unresolved)
- unknown; rule `tests-catalog/1`; gaps: no supporting evidence, budget

#### Requirements (1 on this page)

**Claim 1.** `Specs` (folder at `Specs:.`)

- requirement ID: `PAY-1047`
- documented; rule `requirement-ids/1`
- cites `Specs:Payments.xlsx sheet \"Payouts\" row 18 cells D18`
- disputed by `Specs:notes.docx block 3`

#### Sections

- Tests: 1 of at least 1 (more may exist)
- Requirements: 1 of exactly 3 (2 not shown)

#### Source checks at delivery (separate from the claims)

- `Specs:Payments.xlsx`: changed during the check
- `Specs:notes.docx`: missing

#### Cited files

- `Specs:Payments.xlsx`: sha256 `{h7}` revision `{old}`
- `Specs:notes.docx`: sha256 `{h8}`

- Next: no command can replay this request (the command line cannot set a limit of 4 claims per section); the complete request is `{request}`
"
        )
    );
}

#[test]
fn a_folder_with_two_roots_names_the_root_of_each_location() {
    let status = status("folder:Exporter", &[EXPORTER], Vec::new(), Vec::new());
    let shared = Location {
        source_root_id: format!("src_{}", hex('9', 32)).parse().unwrap(),
        ..EXPORTER.at("lib/Cargo.toml")
    };
    let mut reply = Reply::new(exact(1));
    reply.claims = vec![claim(
        ProfileFocus::Dependencies,
        exporter(),
        property(Property::DeclaredVersion, "0.1"),
        ClaimBasis::Observed,
        "cargo-manifest",
        vec![cite(shared, lines(3, 3), &EXPORTER.rev(), '9')],
        Vec::new(),
    )];
    reply.sections = vec![section(ProfileFocus::Dependencies, 1, exact(1))];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["--in", "Exporter", "--focus", "dependencies"]),
        &status,
        None,
        &reply,
        None,
    );
    let (root_a, root_9) = (EXPORTER.root_id(), format!("src_{}", hex('9', 32)));
    let (id_e, rev_e) = (EXPORTER.index_id(), EXPORTER.rev());
    for line in [
        format!("Folders     \"Exporter\" {id_e} {rev_e}\n"),
        format!("Roots       Exporter {root_a}; Exporter {root_9}\n"),
        format!("Selection   Exporter[{root_a}]:. (subtree)\n"),
        format!("  1. exporter (component at Exporter[{root_a}]:.)\n"),
        format!("     cites Exporter[{root_9}]:lib/Cargo.toml:3\n"),
        format!(
            "  Exporter[{root_9}]:lib/Cargo.toml  sha256 {}\n",
            hash('9')
        ),
    ] {
        assert!(text.contains(&line), "{line:?} in\n{text}");
    }
    for line in [
        format!("- Folders: `Exporter` `{id_e}` `{rev_e}`\n"),
        format!("- Roots: `Exporter` `{root_a}`; `Exporter` `{root_9}`\n"),
        format!("- cites `Exporter[{root_9}]:lib/Cargo.toml:3`\n"),
    ] {
        assert!(markdown.contains(&line), "{line:?} in\n{markdown}");
    }
}

/// Folder names and indexed text are user-controlled. Each takes one literal
/// path in both formats: Markdown punctuation stays literal, surrounding
/// spaces survive, hidden characters are escaped visibly, an escape differs
/// from a literal backslash sequence, and a folder whose name cannot key a
/// location unambiguously is keyed by its index ID.
#[test]
fn user_controlled_labels_print_literally_in_both_formats() {
    const STARS: Folder = Folder {
        name: "*Docs*",
        index: '4',
        root: '4',
        revision: 'a',
        generation: 1,
    };
    const SPACED: Folder = Folder {
        name: " v ",
        index: '5',
        root: '5',
        revision: 'b',
        generation: 1,
    };
    const REVERSED: Folder = Folder {
        name: "ab\u{202E}cd",
        index: '6',
        root: '6',
        revision: 'c',
        generation: 1,
    };
    const COLON: Folder = Folder {
        name: "x:y[z]",
        index: '7',
        root: '7',
        revision: 'd',
        generation: 1,
    };
    let status = status(
        "selection",
        &[STARS, SPACED, REVERSED, COLON],
        Vec::new(),
        Vec::new(),
    );
    // 1,017 bytes, under the 1,024-byte claim text bound; adjacent repeats
    // make backtick runs of two.
    let long = "`*_[x]_*`".repeat(113);
    assert_eq!(long.len(), 1017);
    let mut reply = Reply::new(exact(4));
    reply.claims = vec![
        claim(
            ProfileFocus::Stack,
            subject(SubjectKind::Folder, STARS.at(""), "*Docs*"),
            property(Property::Framework, &long),
            ClaimBasis::Observed,
            "stack-frameworks",
            vec![cite(STARS.at("README.md"), lines(1, 1), &STARS.rev(), '1')],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Stack,
            subject(SubjectKind::Folder, SPACED.at(""), " v "),
            property(Property::Language, "a\\u{1b}b"),
            ClaimBasis::Observed,
            "stack-languages",
            vec![cite(SPACED.at("a.rs"), lines(1, 1), &SPACED.rev(), '2')],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Stack,
            subject(SubjectKind::Directory, REVERSED.at("docs"), "ab\u{202E}cd"),
            property(Property::Language, "a\u{1b}b"),
            ClaimBasis::Observed,
            "stack-languages",
            vec![cite(REVERSED.at("a.rs"), lines(1, 1), &REVERSED.rev(), '2')],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Stack,
            subject(SubjectKind::Folder, COLON.at(""), "x:y[z]"),
            property(Property::Language, " Rust "),
            ClaimBasis::Observed,
            "stack-languages",
            vec![cite(COLON.at("a.rs"), lines(1, 1), &COLON.rev(), '2')],
            Vec::new(),
        ),
    ];
    reply.sections = vec![section(ProfileFocus::Stack, 4, exact(4))];
    let reply = reply.build();
    let (text, markdown) = both(&command(&["--in", "Docs"]), &status, None, &reply, None);
    for raw in ['\u{202E}', '\u{1b}'] {
        assert!(!text.contains(raw) && !markdown.contains(raw), "{raw:?}");
    }
    let [s, p, r, c] = [STARS, SPACED, REVERSED, COLON]
        .map(|folder| (folder.index_id(), folder.rev(), folder.root_id()));
    let folders = format!(
        "Folders     \"*Docs*\" {} {}; \" v \" {} {}; \"ab\\u{{202e}}cd\" {} {}; \"x:y[z]\" {} {}\n",
        s.0, s.1, p.0, p.1, r.0, r.1, c.0, c.1
    );
    let roots = format!(
        "Roots       *Docs* {}; {} {}; {} {}; {} {}\n",
        s.2, p.0, p.2, r.0, r.2, c.0, c.2
    );
    let selection = format!(
        "Selection   *Docs*:. (subtree); {}:. (subtree); {}:. (subtree); {}:. (subtree)\n",
        p.0, r.0, c.0
    );
    for line in [
        folders,
        roots,
        selection,
        "  1. *Docs* (folder at *Docs*:.)\n".to_owned(),
        format!("     framework: {long}\n"),
        format!("  2. \" v \" (folder at {}:.)\n", p.0),
        "     language: \"a\\\\u{1b}b\"\n".to_owned(),
        format!("  3. \"ab\\u{{202e}}cd\" (directory at {}:docs)\n", r.0),
        "     language: \"a\\u{1b}b\"\n".to_owned(),
        format!("  4. x:y[z] (folder at {}:.)\n", c.0),
        "     language: \" Rust \"\n".to_owned(),
    ] {
        assert!(text.contains(&line), "{line:?} in\n{text}");
    }
    let folders = format!(
        "- Folders: `*Docs*` `{}` `{}`; `\" v \"` `{}` `{}`; `\"ab\\u{{202e}}cd\"` `{}` `{}`; `x:y[z]` `{}` `{}`\n",
        s.0, s.1, p.0, p.1, r.0, r.1, c.0, c.1
    );
    for line in [
        folders,
        "- Scope: `selection`\n".to_owned(),
        format!(
            "- Roots: `*Docs*` `{}`; `{}` `{}`; `{}` `{}`; `{}` `{}`\n",
            s.2, p.0, p.2, r.0, r.2, c.0, c.2
        ),
        "**Claim 1.** `*Docs*` (folder at `*Docs*:.`)\n".to_owned(),
        // The whole value, in a fence longer than its backtick runs, padded
        // because it starts and ends with a backtick.
        format!("- framework: ``` {long} ```\n"),
        format!("**Claim 2.** `\" v \"` (folder at `{}:.`)\n", p.0),
        "- language: `\"a\\\\u{1b}b\"`\n".to_owned(),
        format!(
            "**Claim 3.** `\"ab\\u{{202e}}cd\"` (directory at `{}:docs`)\n",
            r.0
        ),
        "- language: `\"a\\u{1b}b\"`\n".to_owned(),
        "- language: `\" Rust \"`\n".to_owned(),
    ] {
        assert!(markdown.contains(&line), "{line:?} in\n{markdown}");
    }
}

#[test]
fn the_literal_path_and_code_spans_keep_every_character() {
    assert_eq!(literal("Exporter"), "Exporter");
    assert_eq!(literal("*Docs*"), "*Docs*");
    assert_eq!(literal(" v "), "\" v \"");
    assert_eq!(literal(""), "\"\"");
    assert_eq!(literal("say \"hi\""), "\"say \\\"hi\\\"\"");
    // A literal backslash sequence and the control it spells differ.
    assert_eq!(literal("a\\u{1b}b"), "\"a\\\\u{1b}b\"");
    assert_eq!(literal("a\u{1b}b"), "\"a\\u{1b}b\"");
    // Directional, zero-width, separator and tag characters are visible.
    assert_eq!(literal("a\u{202E}b"), "\"a\\u{202e}b\"");
    assert_eq!(literal("a\u{2066}b"), "\"a\\u{2066}b\"");
    assert_eq!(literal("a\u{200B}b"), "\"a\\u{200b}b\"");
    assert_eq!(literal("a\u{2028}b"), "\"a\\u{2028}b\"");
    assert_eq!(literal("a\u{FEFF}b"), "\"a\\u{feff}b\"");
    assert_eq!(literal("a\u{E0041}b"), "\"a\\u{e0041}b\"");
    assert_eq!(literal("a\u{85}b"), "\"a\\u{85}b\"");
    assert_eq!(literal("Résumé"), "Résumé");

    assert_eq!(code("v"), "`v`");
    assert_eq!(code("ex`porter"), "``ex`porter``");
    assert_eq!(code("`a"), "`` `a ``");
    assert_eq!(code("a``b"), "```a``b```");
    assert_eq!(code("b "), "` b  `");
    assert_eq!(code("  "), "`  `");
}

#[test]
fn indexed_text_cannot_drive_the_terminal_or_break_the_markdown() {
    let status = status("folder:Exporter", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(1));
    reply.claims = vec![claim(
        ProfileFocus::Stack,
        subject(SubjectKind::Component, EXPORTER.at(""), "ex`porter"),
        property(Property::Framework, "x\u{1b}[2J\ny"),
        ClaimBasis::Observed,
        "cargo-manifest",
        vec![cite(
            EXPORTER.at("Cargo.toml"),
            lines(1, 1),
            &EXPORTER.rev(),
            '1',
        )],
        Vec::new(),
    )];
    reply.sections = vec![section(ProfileFocus::Stack, 1, exact(1))];
    let reply = reply.build();
    let (text, markdown) = both(&command(&["--in", "Exporter"]), &status, None, &reply, None);
    assert!(!text.contains('\u{1b}') && !markdown.contains('\u{1b}'));
    assert!(
        text.contains("\n     framework: \"x\\u{1b}[2J\\u{a}y\"\n"),
        "{text}"
    );
    assert!(
        markdown.contains("\n**Claim 1.** ``ex`porter`` (component at `Exporter:.`)\n"),
        "{markdown}"
    );
    assert!(
        markdown.contains("\n- framework: `\"x\\u{1b}[2J\\u{a}y\"`\n"),
        "{markdown}"
    );
}

/// Claims stand below the section that each one names, also when the reply
/// mixes them, and keep their position in the reply. A solution is a component
/// named by its file. An Office file that nobody opened has its own list and no
/// citation.
#[test]
fn a_solution_and_unopened_office_files_stand_in_their_own_sections() {
    let status = status("folder:Specs", &[SPECS], Vec::new(), Vec::new());
    let solution = || subject(SubjectKind::Component, SPECS.at("net"), "Shop Tools.sln");
    let entry = |line| {
        cite(
            SPECS.at("net/Shop Tools.sln"),
            lines(line, line),
            &SPECS.rev(),
            '1',
        )
    };
    let office = |path: &str, name: &str| {
        claim(
            ProfileFocus::Requirements,
            subject(SubjectKind::File, SPECS.at(path), name),
            property(Property::RequirementLocation, "uninspected"),
            ClaimBasis::Unknown,
            "office-locations",
            Vec::new(),
            vec![ClaimGap::NoSupportingEvidence],
        )
    };
    let mut reply = Reply::new(exact(1));
    reply.claims = vec![
        office("docs/Payout plan.docx", "Payout plan.docx"),
        claim(
            ProfileFocus::Components,
            solution(),
            relation(
                Relation::Contains,
                RelationTarget::Resolved {
                    subject: subject(SubjectKind::Component, SPECS.at("net/Api"), "Api"),
                },
                None,
            ),
            ClaimBasis::Observed,
            "dotnet-solution",
            vec![entry(4)],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Requirements,
            subject(SubjectKind::Folder, SPECS.at(""), "Specs"),
            property(Property::RequirementId, "REQ-12"),
            ClaimBasis::Documented,
            "requirement-ids",
            vec![cite(
                SPECS.at("requirements.md"),
                lines(4, 4),
                &SPECS.rev(),
                '3',
            )],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Components,
            solution(),
            relation(
                Relation::Contains,
                RelationTarget::Unresolved {
                    written: "Old.vcxproj".into(),
                    candidates: Vec::new(),
                },
                None,
            ),
            ClaimBasis::Observed,
            "dotnet-solution",
            vec![entry(8)],
            Vec::new(),
        ),
        office("terms.xlsx", "terms.xlsx"),
    ];
    reply.sections = vec![
        section(ProfileFocus::Components, 2, exact(2)),
        section(ProfileFocus::Requirements, 3, at_least(3)),
    ];
    let reply = reply.build();
    let (text, markdown) = both(&command(&["--in", "Specs"]), &status, None, &reply, None);
    let expected = "
Components (2 on this page)
  2. Shop Tools.sln (component at Specs:net)
     contains Api (component at Specs:net/Api)
     observed; rule dotnet-solution/1
     cites Specs:net/Shop Tools.sln:4
  4. Shop Tools.sln (component at Specs:net)
     contains \"Old.vcxproj\" (unresolved)
     observed; rule dotnet-solution/1
     cites Specs:net/Shop Tools.sln:8

Requirements (1 on this page)
  3. Specs (folder at Specs:.)
     requirement ID: REQ-12
     documented; rule requirement-ids/1
     cites Specs:requirements.md:4

Office files to check (2 on this page)
  1. Payout plan.docx (file at Specs:docs/Payout plan.docx)
     requirement location: uninspected
     unknown; rule office-locations/1; gaps: no supporting evidence
  5. terms.xlsx (file at Specs:terms.xlsx)
     requirement location: uninspected
     unknown; rule office-locations/1; gaps: no supporting evidence

Sections
  Components    2 of exactly 2
  Requirements  3 of at least 3 (more may exist)
";
    assert!(text.contains(expected), "{expected}\nin\n{text}");
    let expected = "
#### Requirements (1 on this page)

**Claim 3.** `Specs` (folder at `Specs:.`)

- requirement ID: `REQ-12`
- documented; rule `requirement-ids/1`
- cites `Specs:requirements.md:4`

#### Office files to check (2 on this page)

**Claim 1.** `Payout plan.docx` (file at `Specs:docs/Payout plan.docx`)

- requirement location: `uninspected`
- unknown; rule `office-locations/1`; gaps: no supporting evidence

**Claim 5.** `terms.xlsx` (file at `Specs:terms.xlsx`)

- requirement location: `uninspected`
- unknown; rule `office-locations/1`; gaps: no supporting evidence

#### Sections
";
    assert!(markdown.contains(expected), "{expected}\nin\n{markdown}");
    // The files are places to look. Nothing of them is cited.
    assert!(!text.contains("docx  sha256") && !text.contains("cites Specs:terms"));
}

/// A page can hold fewer candidates than the request has, and one match does
/// not settle a name while other evidence was not read. Both are said as they
/// are, and a lower bound never reads as the number.
#[test]
fn fewer_candidates_and_a_lower_bound_are_said_as_they_are() {
    let candidate = |path: &str| ProfileCandidate {
        subject: subject(SubjectKind::Component, EXPORTER.at(path), "core"),
        citation: cite(
            EXPORTER.at(&format!("{path}/Cargo.toml")),
            lines(2, 2),
            &EXPORTER.rev(),
            '5',
        ),
    };
    let page = |paths: &[&str], total: ResultTotal, arguments: &[&str]| {
        let complete = matches!(total, ResultTotal::Exact { .. });
        let status = status(
            "group:Payments",
            &[EXPORTER],
            Vec::new(),
            vec![if complete {
                CoverageGap::SizeBudget {}
            } else {
                CoverageGap::TimeBudget {}
            }],
        );
        let mut reply = Reply::new(exact(1));
        reply.candidates = paths.iter().map(|path| candidate(path)).collect();
        reply.sections = vec![section(
            ProfileFocus::Components,
            u32::try_from(paths.len()).unwrap(),
            total,
        )];
        both(&command(arguments), &status, None, &reply.build(), None)
    };
    let named = ["core", "--in", "group:Payments"];
    for (paths, total, arguments, center, heading, count) in [
        (
            &["a", "b"][..],
            exact(40),
            &named[..],
            "Component   \"core\" is ambiguous: it names exactly 40 authorized components; the candidates on this page are below",
            "Candidates (2 of exactly 40, in the reply's order)",
            "  Components    2 of exactly 40 (38 not shown)",
        ),
        (
            &["a", "b"],
            at_least(5),
            &named,
            "Component   \"core\" is ambiguous: it names at least 5 authorized components; the candidates on this page are below",
            "Candidates (2 of at least 5, in the reply's order)",
            "  Components    2 of at least 5 (at least 3 not shown)",
        ),
        (
            &["a"],
            at_least(1),
            &named,
            "Component   \"core\" is not settled: it names at least 1 authorized component, and others may have the same name; the candidates on this page are below",
            "Candidates (1 of at least 1, in the reply's order)",
            "  Components    1 of at least 1 (more may exist)",
        ),
        (
            &["a", "b"],
            exact(2),
            &["--at", "src/lib.rs", "--in", "group:Payments"],
            "Active path src/lib.rs, not settled on one component; the candidates on this page are below",
            "Candidates (2 of exactly 2, in the reply's order)",
            "  Components    2 of exactly 2",
        ),
    ] {
        let (text, markdown) = page(paths, total, arguments);
        for line in [center, heading, count] {
            assert!(text.contains(&format!("\n{line}\n")), "{line:?} in\n{text}");
        }
        assert!(
            markdown.contains(&format!("\n#### {heading}\n")),
            "{heading:?} in\n{markdown}"
        );
    }
}

/// A folder without an index says so and where to look. Files whose number is
/// not known get none, and a freshness that is not current names its folders.
#[test]
fn a_status_says_which_folder_is_missing_uncounted_or_not_current() {
    let mut status = status(
        "group:Payments",
        &[EXPORTER, SPECS],
        Vec::new(),
        vec![
            CoverageGap::MemberUnavailable {
                index_id: IMPORTER.index_id().parse().unwrap(),
                cause: Some(UnavailableCause::NotIndexed),
            },
            CoverageGap::UnsupportedFormat {
                index_id: SPECS.index_id().parse().unwrap(),
                files: None,
            },
            CoverageGap::UnsupportedFormat {
                index_id: EXPORTER.index_id().parse().unwrap(),
                files: Some(3),
            },
        ],
    );
    let folder = |folder: Folder, state| FolderFreshness {
        index_id: Some(folder.index_id().parse().unwrap()),
        describes: FreshnessCoverage::Folder,
        state,
        reason: None,
        checked_unix_ms: 1,
        last_reconciled_unix_ms: None,
        changes: None,
        job: None,
        failure: None,
    };
    status.folders = vec![
        folder(EXPORTER, IndexFreshness::Current),
        folder(SPECS, IndexFreshness::Refreshing),
    ];
    let mut reply = Reply::new(at_least(2));
    reply.sections = vec![section(ProfileFocus::Stack, 0, at_least(0))];
    let reply = reply.build();
    let shown = |least| {
        both(
            &command(&["--in", "group:Payments"]),
            &status,
            Some(least),
            &reply,
            None,
        )
    };
    let missing = IMPORTER.index_id();
    let (text, markdown) = shown(IndexFreshness::Refreshing);
    for line in [
        format!(
            "Coverage    partial: {missing} not indexed yet (see airk index status --in {missing}); an unknown number of files in unsupported formats in Specs; 3 files in unsupported formats in Exporter\n"
        ),
        "Freshness   refreshing (Exporter current; Specs refreshing)\n".to_owned(),
    ] {
        assert!(text.contains(&line), "{line:?} in\n{text}");
    }
    assert!(
        markdown.contains("- Freshness: refreshing (`Exporter` current; `Specs` refreshing)\n"),
        "{markdown}"
    );
}

/// A state can describe only the part of a folder that the read may see, and a
/// measured change has its count. Both forms say so, for one folder too.
#[test]
fn freshness_says_what_it_describes_and_how_many_files_changed() {
    let folder = |folder: Folder, state, describes, changes| FolderFreshness {
        index_id: Some(folder.index_id().parse().unwrap()),
        describes,
        state,
        reason: None,
        checked_unix_ms: 1,
        last_reconciled_unix_ms: None,
        changes,
        job: None,
        failure: None,
    };
    use FreshnessCoverage::{Folder as Whole, Selection};
    use IndexFreshness::{ChangesDetected, Current};
    let mut reply = Reply::new(at_least(2));
    reply.sections = vec![section(ProfileFocus::Stack, 0, at_least(0))];
    let reply = reply.build();
    for (members, folders, least, expected) in [
        (
            &[EXPORTER][..],
            vec![folder(EXPORTER, Current, Whole, None)],
            Current,
            "current",
        ),
        (
            &[EXPORTER],
            vec![folder(EXPORTER, Current, Selection, None)],
            Current,
            "current, for the selected part only",
        ),
        (
            &[EXPORTER],
            vec![folder(EXPORTER, ChangesDetected, Whole, Some(3))],
            ChangesDetected,
            "changes detected, 3 changed files",
        ),
        (
            &[EXPORTER, SPECS],
            vec![
                folder(EXPORTER, Current, Whole, None),
                folder(SPECS, Current, Whole, None),
            ],
            Current,
            "current",
        ),
        (
            &[EXPORTER, SPECS],
            vec![
                folder(EXPORTER, Current, Selection, None),
                folder(SPECS, Current, Whole, None),
            ],
            Current,
            "current (<Exporter> current, for the selected part only; <Specs> current)",
        ),
        (
            &[EXPORTER, SPECS],
            vec![
                folder(EXPORTER, ChangesDetected, Whole, Some(1)),
                folder(SPECS, Current, Whole, None),
            ],
            ChangesDetected,
            "changes detected (<Exporter> changes detected, 1 changed file; <Specs> current)",
        ),
    ] {
        let mut status = status("group:Payments", members, Vec::new(), Vec::new());
        status.folders = folders;
        let (text, markdown) = both(
            &command(&["--in", "group:Payments"]),
            &status,
            Some(least),
            &reply,
            None,
        );
        let plain = expected.replace(['<', '>'], "");
        assert!(text.contains(&format!("\nFreshness   {plain}\n")), "{text}");
        let spans = expected.replace(['<', '>'], "`");
        assert!(
            markdown.contains(&format!("\n- Freshness: {spans}\n")),
            "{markdown}"
        );
    }
}

/// A folder with watching off, or one whose watcher cannot prove that it saw
/// every save, has a dated index: the line gives the age of its last finished
/// check. It never says current without the proof, and never that later
/// changes are ignored. A folder that is unknown for another reason keeps the
/// word unknown, with the date when there is one.
#[test]
fn freshness_of_a_folder_with_a_dated_check_gives_its_age() {
    use airk_core::index_freshness::FreshnessReason::{
        self, EvidenceUnavailable, Polled, Unwatched, WatchGap,
    };
    const NOW: u64 = 1_700_000_000_000;
    let folder = |folder: Folder, state, reason: Option<FreshnessReason>, age_s: Option<u64>| {
        FolderFreshness {
            index_id: Some(folder.index_id().parse().unwrap()),
            describes: FreshnessCoverage::Folder,
            state,
            reason,
            checked_unix_ms: NOW,
            last_reconciled_unix_ms: age_s.map(|age| NOW - age * 1_000),
            changes: None,
            job: None,
            failure: None,
        }
    };
    use IndexFreshness::{Current, Unknown};
    let mut reply = Reply::new(at_least(2));
    reply.sections = vec![section(ProfileFocus::Stack, 0, at_least(0))];
    let reply = reply.build();
    for (members, folders, least, expected) in [
        (
            &[EXPORTER][..],
            vec![folder(EXPORTER, Unknown, Some(Unwatched), Some(20))],
            Unknown,
            "last checked just now, watching off",
        ),
        (
            &[EXPORTER],
            vec![folder(EXPORTER, Unknown, Some(Unwatched), Some(150))],
            Unknown,
            "last checked 2 min ago, watching off",
        ),
        (
            &[EXPORTER],
            vec![folder(
                EXPORTER,
                Unknown,
                Some(Polled),
                Some(3 * 86_400 + 5),
            )],
            Unknown,
            "last checked 3 days ago, later changes may be missing",
        ),
        // No finished check: nothing to date.
        (
            &[EXPORTER],
            vec![folder(EXPORTER, Unknown, Some(Unwatched), None)],
            Unknown,
            "unknown",
        ),
        // Unknown for another reason: the word stays, and the date is given.
        (
            &[EXPORTER],
            vec![folder(EXPORTER, Unknown, Some(WatchGap), Some(150))],
            Unknown,
            "unknown, last checked 2 min ago",
        ),
        // The first read after a pause, when the service had no sample yet.
        (
            &[EXPORTER],
            vec![folder(
                EXPORTER,
                Unknown,
                Some(EvidenceUnavailable),
                Some(150),
            )],
            Unknown,
            "unknown, last checked 2 min ago",
        ),
        // A part of a folder: the date of the whole folder's check is not inferred.
        (
            &[EXPORTER],
            vec![FolderFreshness {
                describes: FreshnessCoverage::Selection,
                ..folder(EXPORTER, Unknown, Some(Unwatched), Some(150))
            }],
            Unknown,
            "unknown, for the selected part only",
        ),
        // The reader holds the proof of a refresh: current stays current.
        (
            &[EXPORTER],
            vec![folder(EXPORTER, Current, Some(Unwatched), Some(0))],
            Current,
            "current",
        ),
        (
            &[EXPORTER, SPECS],
            vec![
                folder(EXPORTER, Unknown, Some(Unwatched), Some(7_300)),
                folder(SPECS, Current, None, Some(0)),
            ],
            Unknown,
            "as of the last checks (<Exporter> last checked 2 hours ago, watching off; <Specs> current)",
        ),
        // Different limits and different dates: each folder has its own.
        (
            &[EXPORTER, SPECS],
            vec![
                folder(EXPORTER, Unknown, Some(Unwatched), Some(7_300)),
                folder(SPECS, Unknown, Some(Polled), Some(150)),
            ],
            Unknown,
            "as of the last checks (<Exporter> last checked 2 hours ago, watching off; <Specs> last checked 2 min ago, later changes may be missing)",
        ),
        (
            &[EXPORTER, SPECS],
            vec![
                folder(EXPORTER, Unknown, Some(Unwatched), Some(3_700)),
                folder(SPECS, Unknown, Some(WatchGap), Some(3_700)),
            ],
            Unknown,
            "unknown (<Exporter> last checked 1 hour ago, watching off; <Specs> unknown, last checked 1 hour ago)",
        ),
    ] {
        let mut status = status("group:Payments", members, Vec::new(), Vec::new());
        status.folders = folders;
        let (text, markdown) = both(
            &command(&["--in", "group:Payments"]),
            &status,
            Some(least),
            &reply,
            None,
        );
        let plain = expected.replace(['<', '>'], "");
        assert!(text.contains(&format!("\nFreshness   {plain}\n")), "{text}");
        let spans = expected.replace(['<', '>'], "`");
        assert!(
            markdown.contains(&format!("\n- Freshness: {spans}\n")),
            "{markdown}"
        );
    }
}

#[test]
fn locators_keep_every_part_of_the_original_location() {
    let span = |start, end| ByteSpan { start, end };
    let cases = [
        (lines(4, 4), None, ":4"),
        (lines(81, 97), None, ":81-97"),
        (DocumentLocation::Block { number: 7 }, None, " block 7"),
        (DocumentLocation::Slide { number: 4 }, None, " slide 4"),
        (
            DocumentLocation::TableRow { table: 2, row: 5 },
            None,
            " table 2 row 5",
        ),
        (
            DocumentLocation::WorksheetRow {
                sheet: "My Payouts".into(),
                row: 18,
            },
            Some("B18:D18"),
            " sheet \"My Payouts\" row 18 cells B18:D18",
        ),
        (
            DocumentLocation::WorksheetRow {
                sheet: "Q\u{202E}3".into(),
                row: 1,
            },
            Some(" A1 "),
            " sheet \"Q\\u{202e}3\" row 1 cells \" A1 \"",
        ),
        (
            DocumentLocation::Mapped {
                region: RegionLocation::Embedded {
                    region_id: "script-1".into(),
                    local_span: span(0, 40),
                    original_spans: vec![span(120, 160)],
                },
            },
            None,
            " region \"script-1\" bytes 0-40 (original bytes 120-160)",
        ),
        (
            DocumentLocation::Mapped {
                region: RegionLocation::NotebookCell {
                    cell_id: Some("c7".into()),
                    position: 3,
                    local_start_line: 1,
                    local_end_line: 4,
                    original_spans: vec![span(10, 20), span(30, 40)],
                },
            },
            None,
            " notebook cell \"c7\" at position 3 lines 1-4 (original bytes 10-20, 30-40)",
        ),
        (
            DocumentLocation::Mapped {
                region: RegionLocation::NotebookCell {
                    cell_id: None,
                    position: 2,
                    local_start_line: 5,
                    local_end_line: 5,
                    original_spans: Vec::new(),
                },
            },
            None,
            " notebook cell at position 2 lines 5-5",
        ),
    ];
    for (location, cells, expected) in cases {
        assert_eq!(locator(&location, cells), expected, "{location:?}");
    }
}

// --- Follow-up commands -----------------------------------------------------

/// The command a text line labelled `label` prints, read back by `shell` and
/// parsed by the CLI parser.
fn replayed(text: &str, label: &str, shell: Shell) -> OverviewCommand {
    let prefix = format!("{label:<12}");
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("no {label} line in\n{text}"));
    let words = words(line, shell);
    assert_eq!(words.first().map(String::as_str), Some("airk"), "{line}");
    match Cli::try_parse_from(&words) {
        Ok(cli) => match cli.command {
            Command::Overview(command) => *command,
            _ => panic!("not an overview: {line}"),
        },
        Err(error) => panic!("{line}: {error}"),
    }
}

/// The parsed request equals the one it must replay, with the same scope and
/// timeout, and passes the CLI's own checks.
fn assert_replays(parsed: &OverviewCommand, args: &OverviewArgs, original: &OverviewCommand) {
    assert_eq!(parsed.args, *args);
    assert_eq!(parsed.scope, original.scope);
    assert_eq!(parsed.output.timeout, original.output.timeout);
    assert!(!parsed.output.json && !parsed.output.markdown);
    assert!(parsed.clone().check().is_ok(), "{parsed:?}");
}

fn page_text(
    command: &OverviewCommand,
    reply: &ProfileReply,
    continuation: Option<&str>,
    shell: Shell,
) -> String {
    let status = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let page = OverviewPage {
        status: &status,
        reply,
        continuation,
    };
    shown(command, &page, Style::Text, shell)
}

#[test]
fn every_printed_follow_up_replays_its_request_through_the_cli_parser() {
    for shell in [Shell::Posix, Shell::PowerShell] {
        // A component that spells a control escape literally, a native next
        // component holding the control itself, controls and a timeout.
        let original = command(&[
            "x\\u{9}y",
            "--in",
            "group:Payments",
            "--path",
            "Exporter:src",
            "--focus",
            "tests",
            "--strict",
            "--detail",
            "--max-bytes",
            "20000",
            "--timeout",
            "500ms",
        ]);
        let mut reply = Reply::new(exact(1));
        reply.subject = Some(exporter());
        reply.sections = vec![section(ProfileFocus::Tests, 0, exact(3))];
        reply.next = Some(NextRead::Overview(ProfileRequest {
            component: Some("core\tlib".into()),
            active_path: None,
            focus: Some(ProfileFocus::Dependencies),
            brief: false,
            limit: 8,
        }));
        let reply = reply.build();
        let text = page_text(&original, &reply, Some("p_9"), shell);
        let next = OverviewArgs {
            component: Some("core\tlib".into()),
            focus: Some(ProfileFocus::Dependencies),
            controls: original.args.controls.clone(),
            ..OverviewArgs::default()
        };
        assert_replays(&replayed(&text, "Next", shell), &next, &original);
        let back = OverviewArgs {
            focus: None,
            ..original.args.clone()
        };
        assert_replays(&replayed(&text, "Back", shell), &back, &original);
        let more = OverviewArgs {
            continuation: Some("p_9".into()),
            ..original.args.clone()
        };
        assert_replays(&replayed(&text, "More", shell), &more, &original);
        let expected = match shell {
            Shell::Posix => [
                "Next        airk overview $'core\\x09lib' --focus dependencies --in group:Payments --path Exporter:src --strict --detail --max-bytes 20000 --timeout 500ms\n",
                "Back        airk overview 'x\\u{9}y' --in group:Payments --path Exporter:src --strict --detail --max-bytes 20000 --timeout 500ms\n",
            ],
            Shell::PowerShell => [
                "Next        airk overview \"core$([char]0x0009)lib\" --focus dependencies --in group:Payments --path Exporter:src --strict --detail --max-bytes 20000 --timeout 500ms\n",
                "Back        airk overview 'x\\u{9}y' --in group:Payments --path Exporter:src --strict --detail --max-bytes 20000 --timeout 500ms\n",
            ],
        };
        for line in expected {
            assert!(text.contains(line), "{line:?} in\n{text}");
        }

        // Values that begin with `-` stay joined to their options, and the
        // native next names a folder path that begins with `-`.
        let original = command(&[
            "--at=-draft.md",
            "--in",
            "Exporter",
            "--exclude-path=-old",
            "--focus",
            "tests",
            "--timeout",
            "2s",
        ]);
        let mut reply = Reply::new(exact(1));
        reply.subject = Some(exporter());
        reply.sections = vec![section(ProfileFocus::Tests, 0, exact(3))];
        reply.next = Some(NextRead::Overview(ProfileRequest {
            component: None,
            active_path: Some(LocationSelector {
                folder: Some("Exporter".into()),
                path: "-notes.md".into(),
            }),
            focus: Some(ProfileFocus::Guidance),
            brief: false,
            limit: 8,
        }));
        let reply = reply.build();
        let text = page_text(&original, &reply, Some("p_1"), shell);
        let next = OverviewArgs {
            at: Some("Exporter:-notes.md".into()),
            focus: Some(ProfileFocus::Guidance),
            ..OverviewArgs::default()
        };
        assert_replays(&replayed(&text, "Next", shell), &next, &original);
        let back = OverviewArgs {
            focus: None,
            ..original.args.clone()
        };
        assert_replays(&replayed(&text, "Back", shell), &back, &original);
        let more = OverviewArgs {
            continuation: Some("p_1".into()),
            ..original.args.clone()
        };
        assert_replays(&replayed(&text, "More", shell), &more, &original);
        let back = "Back        airk overview --at=-draft.md --in Exporter --exclude-path=-old --timeout 2s\n";
        assert!(text.contains(back), "{back:?} in\n{text}");

        // A component that looks like an option follows the end of options;
        // an apostrophe and a typographic quote survive both shells.
        let mut original = command(&["--in", "group:Payments", "--focus", "tests"]);
        original.args.component = Some("-owner's \u{201C}app\u{201D} $HOME `x".into());
        let mut reply = Reply::new(exact(1));
        reply.sections = vec![section(ProfileFocus::Tests, 0, exact(0))];
        let reply = reply.build();
        let text = page_text(&original, &reply, Some("p_2"), shell);
        let back = OverviewArgs {
            focus: None,
            ..original.args.clone()
        };
        assert_replays(&replayed(&text, "Back", shell), &back, &original);
        let more = OverviewArgs {
            continuation: Some("p_2".into()),
            ..original.args.clone()
        };
        assert_replays(&replayed(&text, "More", shell), &more, &original);
    }
}

/// When the command line cannot carry a value or a native setting, the line
/// shows the complete request and says no command replays it.
#[test]
fn a_request_no_command_can_replay_is_shown_whole() {
    let original = command(&["--in", "group:Payments", "--timeout", "30s"]);
    let mut reply = Reply::new(exact(1));
    reply.sections = vec![section(ProfileFocus::Tests, 0, exact(0))];
    reply.next = Some(NextRead::Overview(ProfileRequest {
        component: Some("a\0b".into()),
        active_path: None,
        focus: Some(ProfileFocus::Tests),
        brief: false,
        limit: 8,
    }));
    let reply = ProfileReply {
        schema: PROFILE_SCHEMA.into(),
        member_total: reply.member_total,
        subject: None,
        candidates: Vec::new(),
        claims: Vec::new(),
        sections: reply.sections,
        verification: Vec::new(),
        next: reply.next,
    };
    let text = page_text(&original, &reply, None, Shell::Posix);
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix("Next        "))
        .unwrap();
    let request = line
        .strip_prefix(
            "no command can replay this request (the command line cannot carry one of its values); the complete request is ",
        )
        .unwrap_or_else(|| panic!("{line}"));
    assert!(!request.contains('\0'));
    let request: Value = serde_json::from_str(request).unwrap();
    assert_eq!(
        request,
        json!({
            "next": {
                "op": "overview",
                "input": {"component": "a\u{0}b", "focus": "tests", "brief": false, "limit": 8},
            },
            "controls": {},
            "in": "group:Payments",
            "path": [],
            "repo": [],
            "exclude_path": [],
            "timeout": "30s",
        })
    );
}

#[test]
fn the_entry_point_quotes_for_the_host_shell() {
    let host = if cfg!(windows) {
        Shell::PowerShell
    } else {
        Shell::Posix
    };
    assert_eq!(Shell::host(), host);
    let mut command = command(&["--in", "group:Payments", "--focus", "tests"]);
    command.args.component = Some("owner's app".into());
    let status = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(1));
    reply.sections = vec![section(ProfileFocus::Tests, 0, exact(0))];
    let reply = reply.build();
    let page = OverviewPage {
        status: &status,
        reply: &reply,
        continuation: None,
    };
    let asked = Asked {
        args: &command.args,
        options: &typed(&command),
        control: None,
    };
    for style in [Style::Text, Style::Markdown] {
        assert_eq!(
            render(&asked, &page, style, &std::collections::BTreeMap::new()),
            render_in(&asked, &page, style, host)
        );
    }
}

/// A text legend quotes every folder name, so a `; ` or an ID-shaped run
/// inside a name can never form a record boundary: two different mappings
/// never print the same legend.
#[test]
fn the_text_folder_legend_keeps_each_record_whole() {
    let (id_a, rev_a) = (EXPORTER.index_id(), EXPORTER.rev());
    let (id_b, rev_b) = (SPECS.index_id(), SPECS.rev());
    let legend = |first: String, second: String| {
        let mut status = status("group:Payments", &[EXPORTER, SPECS], Vec::new(), Vec::new());
        status.members[0].name = first;
        status.members[1].name = second;
        let mut reply = Reply::new(exact(2));
        reply.sections = vec![section(ProfileFocus::Stack, 0, exact(0))];
        let reply = reply.build();
        let (text, _) = both(
            &command(&["--in", "group:Payments"]),
            &status,
            None,
            &reply,
            None,
        );
        text.lines()
            .find(|line| line.starts_with("Folders     "))
            .unwrap()
            .to_owned()
    };
    let one = legend(
        "Alpha; one".to_owned(),
        format!("Mid {id_a} {rev_a}; Beta; two"),
    );
    let two = legend(
        format!("Alpha; one {id_a} {rev_a}; Mid"),
        "Beta; two".to_owned(),
    );
    assert_eq!(
        one,
        format!(
            "Folders     \"Alpha; one\" {id_a} {rev_a}; \"Mid {id_a} {rev_a}; Beta; two\" {id_b} {rev_b}"
        )
    );
    assert_eq!(
        two,
        format!(
            "Folders     \"Alpha; one {id_a} {rev_a}; Mid\" {id_a} {rev_a}; \"Beta; two\" {id_b} {rev_b}"
        )
    );
    assert_ne!(one, two);
}

/// The JSON a disclosure line names, after its exact prefix.
fn disclosed(text: &str, label: &str, reason: &str) -> Value {
    let prefix = format!(
        "{label:<12}no command can replay this request ({reason}); the complete request is "
    );
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("no {label} disclosure in\n{text}"));
    serde_json::from_str(line).unwrap()
}

/// Windows PowerShell 5.1 and PowerShell 7 in Legacy mode can strip an
/// embedded ASCII double quote, drop an empty argument, or let a final
/// backslash escape the quotes they add around whitespace. Such a follow-up
/// is never printed as a PowerShell command; the POSIX form still is.
#[test]
fn a_value_powershell_could_change_is_disclosed_instead_of_printed() {
    let powershell = "PowerShell may change an argument that is empty, contains a double quote, or contains whitespace and ends with a backslash before the program receives it";
    let original = command(&[
        "North\"West\"Ops",
        "--in",
        "group:Payments",
        "--focus",
        "tests",
    ]);
    let mut reply = Reply::new(exact(1));
    reply.sections = vec![section(ProfileFocus::Tests, 0, exact(0))];
    reply.next = Some(NextRead::Overview(ProfileRequest {
        component: Some("South\"East\"Ops".into()),
        active_path: None,
        focus: Some(ProfileFocus::Dependencies),
        brief: false,
        limit: 8,
    }));
    let reply = reply.build();

    let text = page_text(&original, &reply, Some("p_4"), Shell::PowerShell);
    let scope = json!({"in": "group:Payments", "path": [], "repo": [], "exclude_path": [], "timeout": null});
    let with_scope = |mut request: Value| {
        for (key, value) in scope.as_object().unwrap() {
            request[key] = value.clone();
        }
        request
    };
    assert_eq!(
        disclosed(&text, "Next", powershell),
        with_scope(json!({
            "next": {
                "op": "overview",
                "input": {
                    "component": "South\"East\"Ops",
                    "focus": "dependencies",
                    "brief": false,
                    "limit": 8,
                },
            },
            "controls": {},
        }))
    );
    assert_eq!(
        disclosed(&text, "Back", powershell),
        with_scope(json!({"args": {"component": "North\"West\"Ops"}}))
    );
    assert_eq!(
        disclosed(&text, "More", powershell),
        with_scope(json!({
            "args": {"component": "North\"West\"Ops", "focus": "tests", "continue": "p_4"},
        }))
    );
    assert!(!text.contains("airk overview"), "{text}");

    // POSIX single quotes keep the double quotes, and the commands replay.
    let text = page_text(&original, &reply, Some("p_4"), Shell::Posix);
    for line in [
        "Next        airk overview 'South\"East\"Ops' --focus dependencies --in group:Payments\n",
        "Back        airk overview 'North\"West\"Ops' --in group:Payments\n",
        "More        airk overview 'North\"West\"Ops' --focus tests --in group:Payments --continue p_4\n",
    ] {
        assert!(text.contains(line), "{line:?} in\n{text}");
    }
    let next = OverviewArgs {
        component: Some("South\"East\"Ops".into()),
        focus: Some(ProfileFocus::Dependencies),
        ..OverviewArgs::default()
    };
    assert_replays(&replayed(&text, "Next", Shell::Posix), &next, &original);
    let back = OverviewArgs {
        focus: None,
        ..original.args.clone()
    };
    assert_replays(&replayed(&text, "Back", Shell::Posix), &back, &original);
    let more = OverviewArgs {
        continuation: Some("p_4".into()),
        ..original.args.clone()
    };
    assert_replays(&replayed(&text, "More", Shell::Posix), &more, &original);

    // A final backslash after whitespace: disclosed in PowerShell, a single-
    // quoted word in POSIX.
    let original = command(&["My App\\", "--in", "group:Payments", "--focus", "tests"]);
    let mut reply = Reply::new(exact(1));
    reply.sections = vec![section(ProfileFocus::Tests, 0, exact(0))];
    let reply = reply.build();
    let text = page_text(&original, &reply, None, Shell::PowerShell);
    assert_eq!(
        disclosed(&text, "Back", powershell),
        with_scope(json!({"args": {"component": "My App\\"}}))
    );
    let text = page_text(&original, &reply, None, Shell::Posix);
    assert!(
        text.contains("\nBack        airk overview 'My App\\' --in group:Payments\n"),
        "{text}"
    );
    let back = OverviewArgs {
        focus: None,
        ..original.args.clone()
    };
    assert_replays(&replayed(&text, "Back", Shell::Posix), &back, &original);
}

/// The CLI accepts no empty value, so no printed follow-up can carry one: an
/// empty argument fails parsing or the CLI's own check for every option.
#[test]
fn the_cli_refuses_every_empty_value() {
    for arguments in [
        &[""][..],
        &["--at", ""],
        &["--in", ""],
        &["--path", ""],
        &["--repo", ""],
        &["--exclude-path", ""],
        &["--continue", ""],
        &["--timeout", ""],
        &["--max-bytes", ""],
        &["--focus", ""],
    ] {
        let line = ["airk", "overview"]
            .into_iter()
            .chain(arguments.iter().copied());
        if let Ok(cli) = Cli::try_parse_from(line) {
            let Command::Overview(command) = cli.command else {
                panic!("not an overview: {arguments:?}");
            };
            assert!(command.check().is_err(), "{arguments:?} was accepted");
        }
    }
}

/// A command that named its service explicitly repeats it, because a follow-up
/// without it would ask another one.
#[test]
fn a_follow_up_asks_the_service_that_answered() {
    let command = command(&["--in", "group:Payments", "--focus", "tests"]);
    let status = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(1));
    reply.sections = vec![section(ProfileFocus::Tests, 0, exact(0))];
    reply.next = next(ProfileFocus::Tests, 4);
    let reply = reply.build();
    let page = OverviewPage {
        status: &status,
        reply: &reply,
        continuation: Some("p_1"),
    };
    let control = std::path::Path::new("D:/My AIRK/state");
    let asked = Asked {
        args: &command.args,
        options: &typed(&command),
        control: Some(control),
    };
    for shell in [Shell::Posix, Shell::PowerShell] {
        let text = render_in(&asked, &page, Style::Text, shell);
        for line in [
            "\nBack        airk --service-runtime-dir 'D:/My AIRK/state' overview --in group:Payments\n",
            "\nMore        airk --service-runtime-dir 'D:/My AIRK/state' overview --focus tests --in group:Payments --continue p_1\n",
        ] {
            assert!(text.contains(line), "{line:?} in\n{text}");
        }
        let request = disclosed(
            &text,
            "Next",
            "the command line cannot set a limit of 4 claims per section",
        );
        assert_eq!(request["service_runtime_dir"], "D:/My AIRK/state");
    }
}

#[test]
fn a_component_that_looks_like_an_option_follows_the_end_of_options() {
    let mut command = command(&["--in", "group:Payments"]);
    command.args.component = Some("-legacy".into());
    command.args.focus = Some(ProfileFocus::Tests);
    let status = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(1));
    reply.sections = vec![section(ProfileFocus::Tests, 0, exact(0))];
    let reply = reply.build();
    let (text, _) = both(&command, &status, None, &reply, None);
    assert!(
        text.ends_with("\nBack        airk overview --in group:Payments -- -legacy\n"),
        "{text}"
    );
    let page = OverviewPage {
        status: &status,
        reply: &reply,
        continuation: None,
    };
    let text = shown(&command, &page, Style::Text, Shell::PowerShell);
    assert!(
        text.ends_with("\nBack        airk overview --in group:Payments -- '-legacy'\n"),
        "{text}"
    );
    let selector = LocationSelector {
        folder: Some("Exporter".into()),
        path: "src/csv.rs".into(),
    };
    assert_eq!(super::selector(&selector), "Exporter:src/csv.rs");
}

/// A service folder that is not Unicode stays exact in every follow-up.
#[cfg(windows)]
#[test]
fn a_follow_up_shows_the_exact_service_folder() {
    use crate::cli::printed::tests::units_after;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let command = command(&["--in", "group:Payments", "--focus", "tests"]);
    let status = status("group:Payments", &[EXPORTER], Vec::new(), Vec::new());
    let mut reply = Reply::new(exact(1));
    reply.sections = vec![section(ProfileFocus::Tests, 0, exact(0))];
    reply.next = next(ProfileFocus::Tests, 4);
    let reply = reply.build();
    let page = OverviewPage {
        status: &status,
        reply: &reply,
        continuation: Some("p_1"),
    };
    let units: Vec<u16> = r"D:\ud800"
        .encode_utf16()
        .chain([0xD800, u16::from(b'x')])
        .collect();
    let control = std::path::PathBuf::from(std::ffi::OsString::from_wide(&units));
    let asked = Asked {
        args: &command.args,
        options: &typed(&command),
        control: Some(&control),
    };
    for style in [Style::Text, Style::Markdown] {
        let shown = render_in(&asked, &page, style, Shell::PowerShell);
        assert!(!shown.contains('\u{FFFD}'), "{shown}");
        // `Next` is disclosed for its limit, `Back` and `More` for the folder.
        for (label, reason) in [
            ("Next", "cannot set a limit of 4 claims"),
            ("Back", "is not valid Unicode"),
            ("More", "is not valid Unicode"),
        ] {
            let line = shown
                .lines()
                .find(|line| line.trim_start_matches("- ").starts_with(label))
                .unwrap();
            assert!(line.contains(reason), "{line}");
            let read = units_after(line, r#""service_runtime_dir":"#);
            assert_eq!(read, control.as_os_str().encode_wide().collect::<Vec<_>>());
        }
    }
}

#[test]
fn a_briefing_renders_entry_point_languages_and_loose_test_files() {
    let paged = status("folder:Exporter", &[EXPORTER], Vec::new(), Vec::new());
    let folder_subject = Subject {
        kind: SubjectKind::Folder,
        at: EXPORTER.at(""),
        location: None,
        name: "Exporter".into(),
    };
    let mut reply = Reply::new(exact(1));
    reply.claims = vec![
        claim(
            ProfileFocus::Components,
            folder_subject.clone(),
            property(Property::EntryPoint, "src/main.py"),
            ClaimBasis::Inferred,
            "entry-names",
            vec![cite(
                EXPORTER.at("src/main.py"),
                lines(1, 6),
                &EXPORTER.rev(),
                '1',
            )],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Stack,
            folder_subject.clone(),
            property(Property::Language, "python"),
            ClaimBasis::Observed,
            "stack-languages",
            vec![cite(
                EXPORTER.at("src/main.py"),
                lines(1, 6),
                &EXPORTER.rev(),
                '1',
            )],
            Vec::new(),
        ),
        claim(
            ProfileFocus::Tests,
            folder_subject,
            property(Property::TestFile, "tests/test_main.py"),
            ClaimBasis::Inferred,
            "test-files",
            vec![cite(
                EXPORTER.at("tests/test_main.py"),
                lines(1, 4),
                &EXPORTER.rev(),
                '2',
            )],
            Vec::new(),
        ),
    ];
    reply.sections = vec![
        section(ProfileFocus::Locations, 0, exact(1)),
        section(ProfileFocus::Stack, 1, exact(1)),
        section(ProfileFocus::Components, 1, exact(1)),
        section(ProfileFocus::Interfaces, 0, unknown()),
        section(ProfileFocus::Dependencies, 0, exact(0)),
        section(ProfileFocus::Deployment, 0, unknown()),
        section(ProfileFocus::Tests, 1, exact(1)),
        section(ProfileFocus::Guidance, 0, exact(0)),
        section(ProfileFocus::Requirements, 0, exact(0)),
    ];
    let reply = reply.build();
    let (text, markdown) = both(
        &command(&["--brief", "--in", "Exporter"]),
        &paged,
        Some(IndexFreshness::Current),
        &reply,
        None,
    );
    assert!(text.contains("entry point: src/main.py"), "{text}");
    assert!(text.contains("language: python"), "{text}");
    assert!(text.contains("test file: tests/test_main.py"), "{text}");
    assert!(text.contains("inferred; rule test-files/1"), "{text}");
    assert!(!text.contains("test command"), "{text}");
    assert!(
        markdown.contains("entry point: `src/main.py`"),
        "{markdown}"
    );
    assert!(markdown.contains("language: `python`"), "{markdown}");
    assert!(
        markdown.contains("test file: `tests/test_main.py`"),
        "{markdown}"
    );
    assert!(
        markdown.contains("inferred; rule `test-files/1`"),
        "{markdown}"
    );
    assert!(!markdown.contains("test command"), "{markdown}");

    // A folder whose only tests were left out in a fixture/example folder has
    // coverage complete and Tests = at_least(0): CLI never says "exactly 0".
    let mut fixture_only = Reply::new(exact(1));
    fixture_only.sections = vec![section(ProfileFocus::Tests, 0, at_least(0))];
    let fixture_only = fixture_only.build();
    let (fx_text, fx_md) = both(
        &command(&["--in", "Exporter", "--focus", "tests"]),
        &paged,
        Some(IndexFreshness::Current),
        &fixture_only,
        None,
    );
    assert!(fx_text.contains("Coverage    complete"), "{fx_text}");
    assert!(
        fx_text.contains("Tests         0 of at least 0 (more may exist)"),
        "{fx_text}"
    );
    assert!(!fx_text.contains("exactly 0"), "{fx_text}");
    assert!(
        fx_md.contains("- Tests: 0 of at least 0 (more may exist)"),
        "{fx_md}"
    );
    assert!(!fx_md.contains("exactly 0"), "{fx_md}");
}

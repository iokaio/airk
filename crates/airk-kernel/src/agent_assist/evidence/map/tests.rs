// SPDX-License-Identifier: Apache-2.0
//! One folder's answers to the lookups of a map, over a small real index.
//! Every expected place, kind and binding is written by hand.
use super::*;
use crate::agent_assist::evidence::fixture::{Indexed, indexed, member, without};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const ROOMY: u64 = 1024 * 1024;

/// What a batch answered, which of its bounds ended it, and how often it asked
/// whether to stop.
struct Answered {
    map: MemberMap,
    /// Entries of the index that it looked at for a name.
    looked_at: u64,
    size: bool,
    time: bool,
    looks: usize,
    /// Source and stored extraction that it read.
    bytes: u64,
}

struct Ask<'a> {
    folder: &'a Indexed,
    member: EvidenceMember,
    scope: CompiledReadScope,
    bounds: Bounds,
    looks: usize,
    max_bytes: u64,
}

impl<'a> Ask<'a> {
    fn of(folder: &'a Indexed) -> Self {
        Self {
            folder,
            member: member(),
            scope: without(&[]),
            bounds: Bounds::service(),
            looks: usize::MAX,
            max_bytes: ROOMY,
        }
    }

    /// The whole root without `gone`, as a request's own exclusion.
    fn excluding(mut self, gone: &str) -> Self {
        self.scope = without(&[gone]);
        self
    }

    fn agent(mut self) -> Self {
        self.member.audience = ReadAudience::Agent;
        self
    }

    fn run(&self, lookups: Vec<MapLookup>) -> Result<Answered> {
        let read = self.folder.kernel.current_reader()?;
        let revision = crate::current::runtime::envelope(&read)?.token;
        let asked = Arc::new(AtomicUsize::new(0));
        let (seen, looks) = (asked.clone(), self.looks);
        let mut maps = Maps::new(
            &self.folder.kernel,
            &read,
            &self.member,
            &self.scope,
            revision,
            self.bounds,
            Instant::now() + Duration::from_secs(120),
            Arc::new(move || seen.fetch_add(1, Ordering::Relaxed) >= looks),
        );
        let map = maps.run(
            &MemberMapAsk {
                lookups,
                checks: Vec::new(),
            },
            self.max_bytes,
        )?;
        Ok(Answered {
            map,
            looked_at: maps.looked_at,
            size: maps.cut.size,
            time: maps.cut.time,
            looks: asked.load(Ordering::Relaxed),
            bytes: maps.bytes,
        })
    }

    fn definitions(&self, written: &str) -> Result<Definitions> {
        let answered = self.run(vec![definitions(written)])?;
        match answered.map.answers.into_iter().next() {
            Some(MapEvidence::Definitions(found)) => Ok(found),
            other => anyhow::bail!("not definitions: {other:?}"),
        }
    }

    fn one(&self, written: &str) -> Result<DefinitionSite> {
        let found = self.definitions(written)?;
        assert!(found.complete);
        assert_eq!(found.inside.len(), 1, "{written}");
        Ok(found.inside.into_iter().next().expect("one"))
    }

    fn references(&self, target: &DefinitionSite) -> Result<Found<Reference>> {
        let answered = self.run(vec![references(target)])?;
        match answered.map.answers.into_iter().next() {
            Some(MapEvidence::References { found, .. }) => Ok(found),
            other => anyhow::bail!("not references: {other:?}"),
        }
    }

    fn calls(&self, definition: &DefinitionSite) -> Result<Found<Reference>> {
        let answered = self.run(vec![calls(definition)])?;
        match answered.map.answers.into_iter().next() {
            Some(MapEvidence::Calls(found)) => Ok(found),
            other => anyhow::bail!("not calls: {other:?}"),
        }
    }

    fn path(&self, path: &str, line: Option<usize>) -> Result<PathMatch> {
        let answered = self.run(vec![place(path, line)])?;
        match answered.map.answers.into_iter().next() {
            Some(MapEvidence::Path(found)) => Ok(found),
            other => anyhow::bail!("not a path: {other:?}"),
        }
    }
}

fn definitions(written: &str) -> MapLookup {
    MapLookup::Definitions {
        written: written.into(),
        max: 5,
    }
}

fn place(path: &str, line: Option<usize>) -> MapLookup {
    MapLookup::Path {
        path: path.into(),
        line,
        max: 5,
    }
}

fn references(target: &DefinitionSite) -> MapLookup {
    MapLookup::References {
        target: Box::new(target.clone()),
        max: 64,
    }
}

fn calls(definition: &DefinitionSite) -> MapLookup {
    MapLookup::Calls {
        definition: Box::new(definition.clone()),
        max: 16,
    }
}

fn lines(start: usize, end: usize) -> DocumentLocation {
    DocumentLocation::Lines { start, end }
}

/// Path, line, kind and what it is bound to.
fn seen(found: &Found<Reference>) -> Vec<(String, usize, UseKind, String)> {
    found
        .items
        .iter()
        .map(|reference| {
            let binding = match &reference.binding {
                Binding::Bound(site) => format!(
                    "{}:{}",
                    site.citation.at.path,
                    line_of(&site.citation.location)
                ),
                other => format!("{other:?}").to_lowercase(),
            };
            (
                reference.site.citation.at.path.clone(),
                line_of(&reference.site.citation.location),
                reference.kind,
                binding,
            )
        })
        .collect()
}

fn row(path: &str, line: usize, kind: UseKind, binding: &str) -> (String, usize, UseKind, String) {
    (path.into(), line, kind, binding.into())
}

fn money() -> Result<Indexed> {
    indexed(&[
        (
            "src/lib.rs",
            "mod money;\nuse crate::money::total;\npub fn due() -> u32 {\n    total(2)\n}\n",
        ),
        (
            "src/money.rs",
            "pub struct Rate {\n    pub share: u32,\n}\nimpl Rate {\n    pub fn total(&self) -> u32 { self.share }\n}\npub fn total(count: u32) -> u32 {\n    count + count\n}\n",
        ),
        (
            "src/other.rs",
            "pub fn unrelated(total: u32) -> u32 {\n    total\n}\npub fn loose() {\n    elsewhere::total(1);\n}\n",
        ),
        (
            "notes.md",
            "# Notes\n\nCall `total()` once.\n\nThe total is fine.\n",
        ),
    ])
}

#[test]
fn a_definition_is_found_by_the_end_of_its_qualified_name() -> Result<()> {
    let folder = money()?;
    let ask = Ask::of(&folder);
    let both = ask.definitions("total")?;
    assert!(both.complete);
    let places: Vec<_> = both
        .inside
        .iter()
        .map(|site| &site.citation.location)
        .collect();
    assert_eq!(places, [&lines(5, 5), &lines(7, 9)]);
    assert_eq!(ask.one("Rate::total")?.citation.location, lines(5, 5));
    // The type itself, never its block of methods.
    assert_eq!(ask.one("Rate")?.citation.location, lines(1, 3));
    // The end of a path is only a hint of a module, so it proves nothing.
    assert!(ask.definitions("money::due")?.inside.is_empty());
    assert!(ask.definitions("Rate")?.proven);
    let hinted = ask.definitions("crate::money::Rate")?;
    assert_eq!(hinted.inside[0].citation.location, lines(1, 3));
    assert!(!hinted.proven);
    assert!(ask.definitions("tot")?.inside.is_empty());
    Ok(())
}

#[test]
fn a_field_or_a_variable_stands_in_only_when_nothing_is_defined() -> Result<()> {
    let folder = money()?;
    let ask = Ask::of(&folder);
    let share = ask.one("share")?;
    assert!(share.declared);
    assert_eq!(share.citation.location, lines(2, 2));
    assert_eq!(ask.one("Rate.share")?, share);
    assert!(ask.definitions("Other.share")?.inside.is_empty());
    assert!(
        ask.definitions("total")?
            .inside
            .iter()
            .all(|site| !site.declared)
    );
    // A parameter is not one.
    assert!(ask.definitions("count")?.inside.is_empty());
    Ok(())
}

#[test]
fn an_import_binds_a_use_and_a_spelling_does_not() -> Result<()> {
    let folder = money()?;
    let ask = Ask::of(&folder);
    let both = ask.definitions("total")?.inside;
    let found = ask.references(&both[1])?;
    assert!(found.complete);
    assert_eq!(
        seen(&found),
        [
            row("notes.md", 3, UseKind::Mention, "unproven"),
            row("src/lib.rs", 2, UseKind::Import, "src/money.rs:7"),
            row("src/lib.rs", 4, UseKind::Call, "src/money.rs:7"),
            row("src/other.rs", 2, UseKind::Read, "elsewhere"),
            row("src/other.rs", 5, UseKind::Call, "unproven"),
        ]
    );
    assert_eq!(found.items[2].site.subject.name, "due");
    Ok(())
}

#[test]
fn a_field_is_read_through_the_type_that_the_file_writes() -> Result<()> {
    let folder = money()?;
    let ask = Ask::of(&folder);
    let found = ask.references(&ask.one("share")?)?;
    assert_eq!(
        seen(&found),
        [row("src/money.rs", 5, UseKind::Read, "src/money.rs:2")]
    );
    Ok(())
}

#[test]
fn calls_are_bound_or_open() -> Result<()> {
    let folder = indexed(&[(
        "a.rs",
        "use std::mem;\nfn one() {}\npub fn all(x: X) {\n    one();\n    mem::take(x);\n    x.go();\n    missing();\n}\n",
    )])?;
    let ask = Ask::of(&folder);
    let found = ask.calls(&ask.one("all")?)?;
    assert!(found.complete);
    assert_eq!(
        seen(&found),
        [
            row("a.rs", 4, UseKind::Call, "a.rs:2"),
            row("a.rs", 5, UseKind::Call, "elsewhere"),
            row("a.rs", 6, UseKind::Call, "member"),
            row("a.rs", 7, UseKind::Call, "unproven"),
        ]
    );
    Ok(())
}

#[test]
fn a_path_is_one_admitted_file_and_a_line_its_definition() -> Result<()> {
    let folder = money()?;
    let ask = Ask::of(&folder);
    let PathMatch::Found(whole) = ask.path("src/money.rs", None)? else {
        panic!("the file is indexed");
    };
    let names: Vec<_> = whole
        .items
        .iter()
        .map(|site| line_of(&site.citation.location))
        .collect();
    assert_eq!(names, [1, 4, 7]);
    let PathMatch::Found(line) = ask.path(".\\src\\money.rs", Some(8))? else {
        panic!("the file is indexed");
    };
    assert_eq!(line.items[0].citation.location, lines(7, 9));
    assert_eq!(
        ask.path("src/money.rs", Some(99))?,
        PathMatch::LineOutOfRange {
            path: "src/money.rs".into(),
            total_lines: 9,
        }
    );
    assert_eq!(ask.path("src/none.rs", None)?, PathMatch::Absent);
    assert_eq!(ask.path("../src/money.rs", None)?, PathMatch::Absent);
    Ok(())
}

/// Decision 195 (#9): a line past the end of one admitted line-based file
/// reports its line count; a line inside the file without a definition keeps
/// today's empty `Found`; duplicate copies report `Copies`; and a withheld or
/// unselected file returns the exact same serialized reply byte-for-byte for
/// a line inside and a line past its end.
#[test]
fn line_out_of_range_reports_limit_only_for_one_admitted_file() -> Result<()> {
    use crate::change_map::Mapping;
    use airk_core::{
        change_map::{ChangeMapRequest, member::MAX_ASK_BYTES},
        scoped_reads::MemberSelection,
    };

    let folder = indexed(&[
        (
            "fees.rs",
            "// header comment\npub fn trail_pass_fee(days: u32) -> u32 {\n    days * 10\n}\n",
        ),
        ("empty.rs", ""),
    ])?;
    let ask = Ask::of(&folder);
    // Line 1 is a comment (inside the 4-line file, no definition): stays Found(empty).
    assert!(matches!(
        ask.path("fees.rs", Some(1))?,
        PathMatch::Found(found) if found.items.is_empty() && found.complete
    ));
    // Line 999 is past the 4-line file: reports LineOutOfRange with total_lines = 4.
    assert_eq!(
        ask.path("fees.rs", Some(999))?,
        PathMatch::LineOutOfRange {
            path: "fees.rs".into(),
            total_lines: 4,
        }
    );
    // Empty file has 0 lines.
    assert_eq!(
        ask.path("empty.rs", Some(1))?,
        PathMatch::LineOutOfRange {
            path: "empty.rs".into(),
            total_lines: 0,
        }
    );

    // Run full map_change + Mapping over the real index and serialize to JSON bytes.
    let map_reply_bytes = |ask: &Ask<'_>, target: &str| -> Result<Vec<u8>> {
        let request: ChangeMapRequest = serde_json::from_value(serde_json::json!({
            "subject": {"kind": "target", "target": target}
        }))?;
        let roots = ask
            .member
            .roots
            .iter()
            .map(|root| root.source_root_id)
            .collect::<Vec<_>>();
        let mut mapping = Mapping::new(
            &request,
            [(
                MemberSelection::whole(ask.member.index_id, roots),
                MAX_ASK_BYTES,
            )],
        );
        let read = ask.folder.kernel.current_reader()?;
        let revision = crate::current::runtime::envelope(&read)?.token;
        let answer = loop {
            match mapping.step(false)? {
                Ok(answer) => break answer,
                Err(open) => {
                    for asked in open {
                        let answered = ask.run(asked.lookups.clone())?;
                        mapping.answered(asked, revision, answered.map.answers)?;
                    }
                }
            }
        };
        Ok(serde_json::to_vec(&answer.page(0, 4)?)?)
    };

    // Admitted file: fees.rs:999 reports line_out_of_range + line_limit, while
    // fees.rs:0 and overflowing line numbers keep today's definition/qualify_target reply.
    let past_end: serde_json::Value =
        serde_json::from_slice(&map_reply_bytes(&ask, "fees.rs:999")?)?;
    assert_eq!(
        past_end["missing"],
        serde_json::json!([{
            "gap": "no_supporting_evidence",
            "evidence": "line_out_of_range",
            "check": "choose_valid_line",
            "line_limit": {"path": "fees.rs", "total_lines": 4}
        }])
    );
    for unchanged in ["fees.rs:0", "fees.rs:99999999999999999999999999999999"] {
        let reply: serde_json::Value = serde_json::from_slice(&map_reply_bytes(&ask, unchanged)?)?;
        assert_eq!(
            reply["missing"],
            serde_json::json!([{
                "gap": "no_supporting_evidence",
                "evidence": "definition",
                "check": "qualify_target"
            }]),
            "{unchanged}"
        );
    }

    // Security invariant (Decision 195): both an unselected (owner-excluded) and
    // a withheld (agent-excluded) file give the EXACT same reply byte-for-byte
    // for a line inside the file (line 2) and a line past its end (line 999).
    let unselected_owner = Ask::of(&folder).excluding("fees.rs");
    let owner_inside = map_reply_bytes(&unselected_owner, "fees.rs:2")?;
    let owner_past_end = map_reply_bytes(&unselected_owner, "fees.rs:999")?;
    assert_eq!(owner_inside, owner_past_end);
    let owner_json: serde_json::Value = serde_json::from_slice(&owner_past_end)?;
    assert_eq!(
        owner_json["missing"],
        serde_json::json!([{
            "gap": "outside_selection",
            "evidence": "definition",
            "check": "widen_selection"
        }])
    );

    let withheld_agent = Ask::of(&folder).excluding("fees.rs").agent();
    let agent_inside = map_reply_bytes(&withheld_agent, "fees.rs:2")?;
    let agent_past_end = map_reply_bytes(&withheld_agent, "fees.rs:999")?;
    assert_eq!(agent_inside, agent_past_end);
    let agent_json: serde_json::Value = serde_json::from_slice(&agent_past_end)?;
    assert_eq!(
        agent_json["missing"],
        serde_json::json!([{
            "gap": "no_supporting_evidence",
            "evidence": "definition",
            "check": "qualify_target"
        }])
    );

    // Over-long path (> MAX_CLAIM_TEXT = 1,024 bytes): never falls through to
    // MissingKind::Definition on an admitted file; reports PathMatch::Cut (and
    // budget/unique_definition in Mapping), while excluded and withheld files
    // stay byte-for-byte identical between line 2 and line 999.
    let directories = "d/".repeat(508);
    let at_limit = format!("{directories}fees0.rs");
    let long_path = format!("{directories}feeslong.rs");
    assert_eq!(at_limit.len(), 1_024);
    assert_eq!(long_path.len(), 1_027);
    // Publish both logical paths with the retained text of fees.rs. The map
    // reads the index, so neither path needs to exist on the host filesystem.
    let kernel = &folder.kernel;
    let read = kernel.current_reader()?;
    let mut projection = kernel.current_scan_projection(&read)?;
    drop(read);
    let fees = projection.artifacts["fees.rs"].clone();
    for path in [&at_limit, &long_path] {
        let mut artifact = fees.clone();
        artifact.path.clone_from(path);
        projection.artifacts.insert(path.to_string(), artifact);
    }
    {
        let writer = kernel.store.lock()?;
        kernel.publish_current_projection(
            &writer,
            &projection,
            &kernel.publication_reservation()?,
        )?;
    }
    let long_ask = Ask::of(&folder);
    assert_eq!(
        long_ask.path(&at_limit, Some(999))?,
        PathMatch::LineOutOfRange {
            path: at_limit,
            total_lines: 4,
        }
    );
    assert_eq!(long_ask.path(&long_path, Some(999))?, PathMatch::Cut);
    let long_reply: serde_json::Value =
        serde_json::from_slice(&map_reply_bytes(&long_ask, &format!("{long_path}:999"))?)?;
    let missing = long_reply["missing"].as_array().expect("missing array");
    assert!(
        missing
            .iter()
            .any(|entry| entry["gap"] == "budget" && entry["evidence"] == "unique_definition"),
        "expected budget/unique_definition for over-long path, got: {missing:?}"
    );
    assert!(
        !missing
            .iter()
            .any(|entry| entry["evidence"] == "definition"),
        "over-long admitted path must not report missing definition: {missing:?}"
    );
    let long_unselected = Ask::of(&folder).excluding(&long_path);
    assert_eq!(
        map_reply_bytes(&long_unselected, &format!("{long_path}:2"))?,
        map_reply_bytes(&long_unselected, &format!("{long_path}:999"))?,
    );
    let long_withheld = Ask::of(&folder).excluding(&long_path).agent();
    assert_eq!(
        map_reply_bytes(&long_withheld, &format!("{long_path}:2"))?,
        map_reply_bytes(&long_withheld, &format!("{long_path}:999"))?,
    );
    Ok(())
}

/// What the selection leaves out never shows, and only an owner is told that a
/// target lies there.
#[test]
fn a_file_outside_the_selection_changes_no_answer() -> Result<()> {
    let folder = money()?;
    let whole = Ask::of(&folder);
    let target = whole.definitions("total")?.inside[1].clone();
    let owner = Ask::of(&folder).excluding("src/other.rs");
    let agent = Ask::of(&folder).excluding("src/other.rs").agent();
    let expected = seen(&whole.references(&target)?)
        .into_iter()
        .filter(|(path, ..)| path != "src/other.rs")
        .collect::<Vec<_>>();
    assert_eq!(seen(&owner.references(&target)?), expected);
    assert_eq!(seen(&agent.references(&target)?), expected);
    let found = owner.definitions("loose")?;
    assert!(found.inside.is_empty() && found.complete);
    assert_eq!(found.outside, PlacesOutside::One);
    let found = agent.definitions("loose")?;
    assert!(found.inside.is_empty() && found.complete);
    assert_eq!(found.outside, PlacesOutside::Unproven);
    assert_eq!(owner.path("src/other.rs", None)?, PathMatch::Outside);
    assert_eq!(agent.path("src/other.rs", None)?, PathMatch::Absent);
    // A use that is tied to a file outside is outside for the owner alone.
    let owner = Ask::of(&folder).excluding("src/money.rs");
    let agent = Ask::of(&folder).excluding("src/money.rs").agent();
    let due = owner.one("due")?;
    assert_eq!(seen(&owner.calls(&due)?)[0].3, "outside");
    assert_eq!(seen(&agent.calls(&due)?)[0].3, "unproven");
    Ok(())
}

#[test]
fn two_excluded_root_copies_count_as_two_for_an_owner() -> Result<()> {
    use airk_core::{identity::Incarnation, index_catalog::SourceRootId, location_tree::TreeRoot};

    let folder = indexed(&[
        ("src/other.rs", "pub fn primary() {}\n"),
        ("@archive/src/other.rs", "pub fn archived() {}\n"),
    ])?;
    let mut ask = Ask::of(&folder);
    ask.member.roots.push(TreeRoot {
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([4; 16])),
        aliases: vec!["archive".into()],
    });
    assert_eq!(ask.path("src/other.rs", None)?, PathMatch::Copies);
    ask.scope = without(&["src/other.rs", "@archive/src/other.rs"]);
    assert_eq!(ask.path("src/other.rs", None)?, PathMatch::OutsideTwice);
    assert_eq!(ask.agent().path("src/other.rs", None)?, PathMatch::Absent);
    Ok(())
}

/// The files that carry a name and are left out are not looked at, however many
/// they are and wherever they sort.
#[test]
fn excluded_files_with_the_same_name_cost_a_lookup_nothing() -> Result<()> {
    let kept = [
        ("src/a.rs", "pub fn total() -> u32 { 1 }\n"),
        ("src/b.rs", "pub fn other() -> u32 { 2 }\n"),
    ];
    let archived: Vec<(String, &str)> = (0..200)
        .map(|at| (format!("archive/{at}.rs"), "pub fn total() -> u32 { 0 }\n"))
        .collect();
    let mut every = kept.to_vec();
    every.extend(archived.iter().map(|(path, text)| (path.as_str(), *text)));
    let (quiet, loud) = (indexed(&kept)?, indexed(&every)?);
    for agent in [false, true] {
        let ask = |folder| {
            let ask = Ask::of(folder).excluding("archive");
            if agent { ask.agent() } else { ask }
        };
        let answers = |folder| -> Result<(MapEvidence, u64)> {
            let answered = ask(folder).run(vec![definitions("total")])?;
            assert!(!answered.size && !answered.time);
            Ok((unpublished(&answered.map.answers[0])?, answered.looked_at))
        };
        let (one, same) = (answers(&loud)?, answers(&quiet)?);
        assert_eq!(one, same);
        assert_eq!(one.1, 2);
        let MapEvidence::Definitions(found) = one.0 else {
            panic!("definitions");
        };
        assert_eq!((found.inside.len(), found.complete), (1, true));
    }
    Ok(())
}

/// The owner is told of one place outside the selection only when the whole
/// written name is there once.
#[test]
fn a_name_is_outside_only_when_all_of_it_is_there_once() -> Result<()> {
    let folder = indexed(&[
        ("src/lib.rs", "pub fn kept() -> u32 { 1 }\n"),
        (
            "gone/one.rs",
            "pub struct A;\nimpl A { pub fn total(&self) -> u32 { 1 } }\npub fn once() {}\npub fn twice() {}\n",
        ),
        (
            "gone/two.rs",
            "pub struct B;\nimpl B { pub fn total(&self) -> u32 { 2 } }\npub fn twice() {}\n",
        ),
    ])?;
    let owner = Ask::of(&folder).excluding("gone");
    for (written, outside) in [
        ("once", PlacesOutside::One),
        ("A::total", PlacesOutside::One),
        ("B::total", PlacesOutside::One),
        ("C::total", PlacesOutside::None),
        ("total", PlacesOutside::Several),
        ("twice", PlacesOutside::Several),
        ("never", PlacesOutside::None),
    ] {
        let found = owner.definitions(written)?;
        assert!(found.inside.is_empty() && found.complete, "{written}");
        assert_eq!(found.outside, outside, "{written}");
    }
    let agent = Ask::of(&folder).excluding("gone").agent();
    for written in ["once", "twice", "never"] {
        let found = agent.definitions(written)?;
        assert_eq!(found.outside, PlacesOutside::Unproven, "{written}");
    }
    // An import names the file outside, and something that it does not define or
    // defines twice.
    let folder = indexed(&[
        (
            "src/lib.rs",
            "mod money;\nuse crate::money::{both, never, total};\npub fn due() {\n    total();\n    never();\n    both();\n}\n",
        ),
        (
            "src/money.rs",
            "pub fn total() {}\n#[cfg(windows)]\npub fn both() {}\n#[cfg(unix)]\npub fn both() {}\n",
        ),
    ])?;
    let owner = Ask::of(&folder).excluding("src/money.rs");
    let bound: Vec<_> = seen(&owner.calls(&owner.one("due")?)?)
        .into_iter()
        .map(|(.., binding)| binding)
        .collect();
    assert_eq!(bound, ["outside", "unproven", "unproven"]);
    Ok(())
}

/// A condition on the declaration of a module is not cited with a call into it,
/// so nothing is bound through it.
#[test]
fn a_module_under_a_condition_binds_nothing() -> Result<()> {
    let binding = |declared: &str| -> Result<String> {
        let folder = indexed(&[
            (
                "src/lib.rs",
                &format!("{declared}\nuse crate::rates::total;\npub fn due() {{ total(); }}\n"),
            ),
            ("src/rates.rs", "pub fn total() {}\n"),
        ])?;
        let ask = Ask::of(&folder);
        Ok(seen(&ask.calls(&ask.one("due")?)?)[0].3.clone())
    };
    assert_eq!(binding("mod rates;")?, "src/rates.rs:1");
    assert_eq!(
        binding("#[cfg(feature = \"export\")] mod rates;")?,
        "unproven"
    );
    Ok(())
}

/// `#[cfg(test)] mod tests;` is the ordinary place of Rust tests, and only a
/// test build has a use there. No other condition is left out, and code outside
/// the module does not reach into it.
#[test]
fn a_test_module_binds_for_the_tests_in_it() -> Result<()> {
    let uses = |declared: &str, name: &str| -> Result<Vec<(String, usize, UseKind, String)>> {
        let folder = indexed(&[
            ("src/lib.rs", &format!("mod money;\n{declared}\n")),
            ("src/money.rs", "pub fn total() {}\n"),
            (
                &format!("src/{name}.rs"),
                "use crate::money::total;\n#[test]\nfn adds() { total(); }\npub fn helper() {}\n",
            ),
            (
                "src/due.rs",
                &format!("use crate::{name}::helper;\npub fn pays() {{ helper(); }}\n"),
            ),
        ])?;
        let ask = Ask::of(&folder);
        let mut found = ask.calls(&ask.one("adds")?)?;
        found.items.extend(ask.calls(&ask.one("pays")?)?.items);
        Ok(seen(&found))
    };
    let call = |name: &str, binding: &str| {
        [
            row(&format!("src/{name}.rs"), 3, UseKind::Call, binding),
            row("src/due.rs", 2, UseKind::Call, "unproven"),
        ]
    };
    let common = "#[cfg(test)]\nmod tests;\nmod due;";
    assert_eq!(uses(common, "tests")?, call("tests", "src/money.rs:1"));
    for other in [
        "#[cfg(test)]\nmod tests;\n#[cfg(unix)]\nmod tests;\nmod due;",
        "#[cfg(all(test, unix))]\nmod tests;\nmod due;",
    ] {
        assert_eq!(uses(other, "tests")?, call("tests", "unproven"), "{other}");
    }
    // A file whose row would not say that it is a test keeps the condition open.
    let checks = "#[cfg(test)]\nmod checks;\nmod due;";
    assert_eq!(uses(checks, "checks")?, call("checks", "unproven"));
    Ok(())
}

#[test]
fn declared_test_directories_bind_below_src() -> Result<()> {
    let folder = indexed(&[
        ("src/lib.rs", "mod money;\n"),
        (
            "src/money.rs",
            "#[cfg(test)]\nmod tests;\npub fn total() {}\n",
        ),
        (
            "src/money/tests/mod.rs",
            "mod cases;\nuse super::total;\n#[test]\nfn from_module() { total(); }\n",
        ),
        (
            "src/money/tests/cases.rs",
            "use crate::money::total;\n#[test]\nfn from_cases() { total(); }\n",
        ),
        (
            "src/money/tests/undeclared.rs",
            "use crate::money::total;\n#[test]\nfn from_undeclared() { total(); }\n",
        ),
        (
            "src/money/tests/shadow/lib.rs",
            "mod money;\nuse crate::money::total;\n#[test]\nfn from_shadow() { total(); }\n",
        ),
        ("src/money/tests/shadow/money.rs", "pub fn total() {}\n"),
        // Even this apparent chain from a crate root beside tests is unproved.
        ("lib.rs", "mod tests;\npub fn total() {}\n"),
        ("tests/mod.rs", "mod integration;\n"),
        (
            "tests/integration.rs",
            "use crate::total;\n#[test]\nfn from_integration() { total(); }\n",
        ),
    ])?;
    let ask = Ask::of(&folder);
    for (name, expected) in [
        (
            "from_module",
            row("src/money/tests/mod.rs", 4, UseKind::Call, "src/money.rs:3"),
        ),
        (
            "from_cases",
            row(
                "src/money/tests/cases.rs",
                3,
                UseKind::Call,
                "src/money.rs:3",
            ),
        ),
        (
            "from_undeclared",
            row(
                "src/money/tests/undeclared.rs",
                3,
                UseKind::Call,
                "unproven",
            ),
        ),
        (
            "from_shadow",
            row(
                "src/money/tests/shadow/lib.rs",
                4,
                UseKind::Call,
                "unproven",
            ),
        ),
        (
            "from_integration",
            row("tests/integration.rs", 3, UseKind::Call, "unproven"),
        ),
    ] {
        assert_eq!(seen(&ask.calls(&ask.one(name)?)?), [expected], "{name}");
    }
    Ok(())
}

/// Each of the four lookups, stopped at every moment by the time and at a byte
/// limit. The answer is always there, always says that it was cut, and never
/// holds what the whole answer does not.
#[test]
fn each_lookup_that_time_or_bytes_end_says_so() -> Result<()> {
    let folder = money()?;
    let whole = Ask::of(&folder);
    let target = whole.definitions("total")?.inside[1].clone();
    let due = whole.one("due")?;
    let complete = |answer: &MapEvidence| match answer {
        MapEvidence::Definitions(found) => (found.complete, found.inside.len()),
        MapEvidence::Path(PathMatch::Cut) => (false, 0),
        MapEvidence::Path(PathMatch::Found(found)) => (found.complete, found.items.len()),
        MapEvidence::References { found, .. } | MapEvidence::Calls(found) => {
            (found.complete, found.items.len())
        }
        other => panic!("an answer without a completeness: {other:?}"),
    };
    for lookup in [
        definitions("total"),
        place("src/money.rs", None),
        references(&target),
        calls(&due),
    ] {
        let full = whole.run(vec![lookup.clone()])?;
        let (finished, count) = complete(&full.map.answers[0]);
        assert!(finished && count > 0 && !full.size && !full.time);
        for looks in 0..full.looks {
            let mut ask = Ask::of(&folder);
            ask.looks = looks;
            let answered = ask.run(vec![lookup.clone()])?;
            let (finished, some) = complete(&answered.map.answers[0]);
            assert!(!finished && answered.time, "{lookup:?} after {looks}");
            assert!(some <= count);
        }
        for bytes in [0, 1, 64] {
            let mut ask = Ask::of(&folder);
            ask.bounds.read_bytes = bytes;
            let answered = ask.run(vec![lookup.clone()])?;
            let (finished, some) = complete(&answered.map.answers[0]);
            assert!(
                !finished && answered.size && !answered.time,
                "{lookup:?} in {bytes}"
            );
            assert!(some < count);
        }
    }
    Ok(())
}

/// The reply has room for every question's answer, however small it is.
#[test]
fn a_reply_without_room_answers_every_question_as_cut() -> Result<()> {
    let folder = money()?;
    let mut ask = Ask::of(&folder);
    let target = ask.definitions("total")?.inside[1].clone();
    let lookups = vec![
        definitions("total"),
        references(&target),
        definitions("due"),
    ];
    let full = ask.run(lookups.clone())?.map;
    ask.max_bytes = 3 * CUT_ANSWER_BYTES + 900;
    let answered = ask.run(lookups)?;
    assert!(answered.size);
    assert_eq!(answered.map.answers.len(), 3);
    assert!(json_bytes(&answered.map)? < ask.max_bytes + 64);
    assert_ne!(answered.map.answers, full.answers);
    let MapEvidence::References { found, .. } = &answered.map.answers[1] else {
        panic!("references");
    };
    assert!(!found.complete);
    Ok(())
}

#[test]
fn a_phrase_and_a_requirement_are_the_passages_that_define_them() -> Result<()> {
    let folder = indexed(&[
        (
            "spec.md",
            "# Spec\n\nSettlement date: the day the bank pays.\n\n## REQ-12 Export every row\n\nSee REQ-12 and the settlement date.\n",
        ),
        (
            "a.rs",
            "/// Carries out REQ-12.\npub fn export() {}\nconst DAY: &str = \"settlement date\";\n",
        ),
    ])?;
    let ask = Ask::of(&folder);
    let phrase = ask.one("Settlement date")?;
    assert_eq!(phrase.subject.kind, SubjectKind::DocumentPart);
    assert_eq!(phrase.citation.location, lines(3, 3));
    let requirement = ask.one("REQ-12")?;
    assert_eq!(requirement.citation.location, lines(5, 5));
    assert_eq!(
        seen(&ask.references(&requirement)?),
        [
            row("a.rs", 1, UseKind::Mention, "unproven"),
            row("spec.md", 7, UseKind::Mention, "unproven"),
        ]
    );
    assert_eq!(
        seen(&ask.references(&phrase)?),
        [
            row("a.rs", 3, UseKind::Mention, "unproven"),
            row("spec.md", 7, UseKind::Mention, "unproven"),
        ]
    );
    Ok(())
}

/// One root may hold several components, and only a manifest that names one
/// owns what lies below it.
#[test]
fn a_component_is_the_nearest_manifest_that_names_one() -> Result<()> {
    let folder = indexed(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"one\"]\n"),
        (
            "one/Cargo.toml",
            "[package]\nname = \"one\"\nversion = \"1.0.0\"\n",
        ),
        ("one/src/lib.rs", "pub fn one() {}\n"),
        (
            "two/package.json",
            "{\"name\": \"two\", \"version\": \"1.0.0\"}\n",
        ),
        ("two/src/a.ts", "export const a = 1;\n"),
        ("loose/a.rs", "pub fn loose() {}\n"),
        ("net/a.cs", "class A {}\n"),
    ])?;
    let component = |ask: &Ask<'_>, path: &str| -> Result<Option<String>> {
        let mut at = ask.member.selection.arms[0].include.at.clone();
        at.path = path.into();
        let answered = ask.run(vec![MapLookup::Component { at }])?;
        match &answered.map.answers[0] {
            MapEvidence::Component(ComponentOwner::Component(at)) => Ok(Some(at.path.clone())),
            MapEvidence::Component(ComponentOwner::Unsettled) => Ok(None),
            other => anyhow::bail!("not a component: {other:?}"),
        }
    };
    let ask = Ask::of(&folder);
    assert_eq!(component(&ask, "one/src/lib.rs")?.as_deref(), Some("one"));
    assert_eq!(component(&ask, "two/src/a.ts")?.as_deref(), Some("two"));
    assert_eq!(component(&ask, "loose/a.rs")?, None);
    assert_eq!(component(&ask, "net/a.cs")?, None);
    // A manifest that the selection leaves out settles nothing.
    let ask = Ask::of(&folder).excluding("one/Cargo.toml");
    assert_eq!(component(&ask, "one/src/lib.rs")?, None);
    Ok(())
}

/// A file that the selection leaves out has no part in what an import means,
/// and costs a lookup nothing. The two folders differ only in that file.
#[test]
fn an_excluded_file_changes_neither_an_answer_nor_its_work() -> Result<()> {
    let files = [
        (
            "web/rates.ts",
            "export function total(n: number) {\n    return n;\n}\n",
        ),
        (
            "web/due.ts",
            "import { total } from './rates';\nexport function due() {\n    return total(2);\n}\n",
        ),
    ];
    let other = (
        "web/rates.js",
        "export function total(n) {\n    return n;\n}\n",
    );
    let quiet = indexed(&files)?;
    let loud = indexed(&[files[0], files[1], other])?;
    // Without the exclusion the import could mean either file.
    let open = Ask::of(&loud);
    let due = open.one("due")?;
    assert_eq!(
        seen(&open.calls(&due)?),
        [row("web/due.ts", 3, UseKind::Call, "unproven")]
    );
    for agent in [false, true] {
        let answers = |folder| -> Result<(Vec<MapEvidence>, u64)> {
            let mut ask = Ask::of(folder).excluding("web/rates.js");
            if agent {
                ask = ask.agent();
            }
            let target = ask.one("total")?;
            let due = ask.one("due")?;
            assert_eq!(
                seen(&ask.calls(&due)?),
                [row("web/due.ts", 3, UseKind::Call, "web/rates.ts:1")]
            );
            let answered = ask.run(vec![
                definitions("total"),
                references(&target),
                calls(&due),
                place("web/rates.ts", None),
            ])?;
            assert!(!answered.size && !answered.time);
            Ok((answered.map.answers, answered.bytes))
        };
        let (mut one, work) = answers(&loud)?;
        let (mut two, same) = answers(&quiet)?;
        // Two folders have two publications.
        for answer in one.iter_mut().chain(&mut two) {
            *answer = unpublished(answer)?;
        }
        assert_eq!(one, two);
        assert_eq!(work, same);
    }
    Ok(())
}

/// The same evidence under one fixed revision.
fn unpublished(answer: &MapEvidence) -> Result<MapEvidence> {
    fn fixed(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                for (name, value) in fields {
                    if name == "revision" {
                        *value = format!("airk-r1:{}:1:{}", "4".repeat(32), "5".repeat(64)).into();
                    } else {
                        fixed(value);
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(fixed),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(answer)?;
    fixed(&mut value);
    Ok(serde_json::from_value(value)?)
}

/// A file beside the crate, an export under another name and an inline module
/// are the places where a spelling suggests the wrong definition.
#[test]
fn a_decoy_with_the_right_name_is_never_bound() -> Result<()> {
    let folder = indexed(&[
        (
            "src/lib.rs",
            "#[path = \"actual.rs\"]\nmod rates;\nuse crate::rates::total;\npub fn due() -> u32 {\n    total(2)\n}\npub fn local() -> u32 { 1 }\n",
        ),
        ("src/actual.rs", "pub fn total(n: u32) -> u32 { n }\n"),
        ("src/rates.rs", "pub fn total(n: u32) -> u32 { n + 1 }\n"),
        (
            "web/rates.js",
            "function total() { return 1; }\nfunction implementation() { return 2; }\nexport { implementation as total };\n",
        ),
        (
            "web/due.js",
            "import { total } from './rates.js';\nexport function bill() {\n    return total();\n}\n",
        ),
        ("crate/src/lib.rs", "mod a;\npub fn helper() -> u32 { 1 }\n"),
        (
            "crate/src/a.rs",
            "fn helper() -> u32 { 2 }\nmod tests {\n    use super::helper;\n    fn checks() {\n        helper();\n    }\n}\n",
        ),
    ])?;
    let ask = Ask::of(&folder);
    let bound = |name: &str| -> Result<Vec<String>> {
        let found = seen(&ask.calls(&ask.one(name)?)?);
        Ok(found.into_iter().map(|(.., binding)| binding).collect())
    };
    assert_eq!(bound("due")?, ["unproven"]);
    assert_eq!(bound("bill")?, ["unproven"]);
    // `super` of an inline module is its own file.
    assert_eq!(bound("checks")?, ["crate/src/a.rs:1"]);
    Ok(())
}

/// Two definitions on one line are two, whether they are asked for together or
/// one by one, and each keeps its own condition.
#[test]
fn two_definitions_on_one_line_are_never_taken_for_each_other() -> Result<()> {
    let folder = indexed(&[(
        "a.rs",
        "fn alpha() {} #[cfg(feature = \"b\")] fn beta() { gamma() }\nfn gamma() {}\nfn caller() { alpha() }\n",
    )])?;
    let ask = Ask::of(&folder);
    let together = ask
        .run(vec![definitions("alpha"), definitions("beta")])?
        .map
        .answers;
    for (name, answer) in ["alpha", "beta"].into_iter().zip(together) {
        let MapEvidence::Definitions(found) = answer else {
            panic!("definitions");
        };
        assert_eq!(found, ask.definitions(name)?);
        let site = ask.one(name)?;
        assert_eq!(site.subject.name, name);
        assert_eq!(site.citation.location, lines(1, 1));
        let guards: Vec<_> = site.guards.iter().map(|guard| &guard.expression).collect();
        assert_eq!(guards.len(), usize::from(name == "beta"), "{guards:?}");
    }
    // Both lie on the line, so a path with it names both.
    let PathMatch::Found(line) = ask.path("a.rs", Some(1))? else {
        panic!("the file is indexed");
    };
    let names: Vec<_> = line.items.iter().map(|site| &site.subject.name).collect();
    assert_eq!(names, ["alpha", "beta"]);
    // The call on that line belongs to one of them, and no line says which.
    let alpha = ask.one("alpha")?;
    let shared = ask.calls(&alpha)?;
    assert!(shared.items.is_empty() && !shared.complete);
    // A use elsewhere still binds the one that it names.
    let used = ask.references(&alpha)?;
    assert_eq!(seen(&used), [row("a.rs", 3, UseKind::Call, "a.rs:1")]);
    Ok(())
}

/// A callee without a name is one open call, so nothing else is the only one.
#[test]
fn a_call_that_has_no_name_is_told() -> Result<()> {
    let folder = indexed(&[(
        "a.rs",
        "fn known() {}\nfn run(callbacks: Vec<fn()>) {\n    known();\n    callbacks[0]();\n}\n",
    )])?;
    let ask = Ask::of(&folder);
    let found = ask.calls(&ask.one("run")?)?;
    assert_eq!(
        seen(&found),
        [
            row("a.rs", 3, UseKind::Call, "a.rs:1"),
            row("a.rs", 4, UseKind::Call, "unproven"),
        ]
    );
    assert_eq!(found.items[1].written, "callbacks[0]");
    Ok(())
}

/// A file with more uses than one answer holds is read up to that many, and a
/// long condition is never copied.
#[test]
fn uses_are_read_up_to_the_cap_and_a_long_condition_is_none() -> Result<()> {
    let long = "x > 0 && ".repeat(200) + "true";
    let calls = "        total();\n".repeat(300);
    let folder = indexed(&[(
        "a.rs",
        &format!("fn total() {{}}\nfn run(x: u32) {{\n    if {long} {{\n{calls}    }}\n}}\n"),
    )])?;
    let ask = Ask::of(&folder);
    let answered = ask.run(vec![references(&ask.one("total")?)])?;
    assert!(answered.size);
    let MapEvidence::References { found, .. } = &answered.map.answers[0] else {
        panic!("references");
    };
    assert_eq!((found.items.len(), found.complete), (64, false));
    let first = &found.items[0];
    assert!(first.guards.is_empty() && !first.guards_complete);
    Ok(())
}

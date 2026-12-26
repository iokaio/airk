// SPDX-License-Identifier: Apache-2.0
//! How the answers of several folders become one selection's evidence. The
//! expected values are written by hand from the answers that each case gives.
use super::*;
use airk_core::change_map::member::MAX_ASK_BYTES;
use airk_core::{
    DocumentLocation,
    change_map::MissingKind,
    project_profile::{Subject, SubjectKind},
    result_page::ResultTotal,
};
use serde_json::{Value, json};

const FIRST: &str = "idx_11111111111111111111111111111111";
const SECOND: &str = "idx_22222222222222222222222222222222";
const THIRD: &str = "idx_77777777777777777777777777777777";
const ROOT: &str = "src_33333333333333333333333333333333";
const REVISION: &str = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555";
const LATER: &str = "airk-r1:44444444444444444444444444444444:8:5555555555555555555555555555555555555555555555555555555555555555";

fn index(id: &str) -> IndexId {
    id.parse().unwrap()
}

fn at(folder: &str, path: &str) -> Location {
    serde_json::from_value(json!({
        "index_id": folder, "source_root_id": ROOT, "path": path,
    }))
    .unwrap()
}

fn request() -> ChangeMapRequest {
    serde_json::from_value(json!({"subject": {"kind": "target", "target": "total"}})).unwrap()
}

fn mapping(request: &ChangeMapRequest) -> Mapping<'_> {
    // Given in the wrong order, to show that the order is the index's.
    of_folders(request, &[SECOND, FIRST])
}

fn of_folders<'a>(request: &'a ChangeMapRequest, folders: &[&str]) -> Mapping<'a> {
    Mapping::new(
        request,
        folders.iter().map(|id| {
            let root = serde_json::from_value(json!(ROOT)).unwrap();
            (MemberSelection::whole(index(id), [root]), MAX_ASK_BYTES)
        }),
    )
}

fn site(folder: &str, path: &str) -> DefinitionSite {
    let location = DocumentLocation::Lines { start: 3, end: 5 };
    DefinitionSite {
        subject: Subject {
            kind: SubjectKind::Symbol,
            at: at(folder, path),
            location: Some(location.clone()),
            name: "total".into(),
        },
        phrase: None,
        file_role: FileRole::Source,
        language: "rust".into(),
        citation: serde_json::from_value(json!({
            "at": at(folder, path),
            "revision": REVISION,
            "content_hash": "66".repeat(32),
            "location": location,
        }))
        .unwrap(),
        guards: Vec::new(),
        guards_complete: true,
        declared: false,
        cited_cells: Vec::new(),
    }
}

fn defined(inside: Vec<DefinitionSite>, complete: bool) -> MapEvidence {
    MapEvidence::Definitions(Definitions {
        inside,
        proven: true,
        complete,
        outside: PlacesOutside::Unproven,
    })
}

fn definitions() -> MapLookup {
    MapLookup::Definitions {
        written: "total".into(),
        max: 5,
    }
}

fn place() -> MapLookup {
    MapLookup::Path {
        path: "a.rs".into(),
        line: None,
        max: 5,
    }
}

fn view<'a>(mapping: &'a Mapping<'a>) -> View<'a> {
    View {
        mapping,
        open: BTreeMap::new(),
    }
}

fn answer(
    mapping: &mut Mapping<'_>,
    folder: &str,
    lookup: MapLookup,
    evidence: MapEvidence,
) -> Result<()> {
    mapping.answered(
        Asked {
            index_id: index(folder),
            lookups: vec![lookup],
        },
        REVISION.parse()?,
        vec![evidence],
    )
}

#[test]
fn one_definition_is_the_only_one_once_every_folder_has_answered_completely() -> Result<()> {
    let request = request();
    let mut mapping = mapping(&request);
    // Both folders are asked, in index order.
    let asked = mapping.step(false)?.err().unwrap();
    assert_eq!(
        asked.iter().map(|asked| asked.index_id).collect::<Vec<_>>(),
        [index(FIRST), index(SECOND)]
    );

    answer(
        &mut mapping,
        FIRST,
        definitions(),
        defined(vec![site(FIRST, "a.rs")], true),
    )?;
    let mut open = view(&mapping);
    let found = open.definitions("total", 5)?;
    assert_eq!(found.inside.len(), 1);
    assert!(!found.complete, "the second folder is still open");
    assert_eq!(open.open.keys().collect::<Vec<_>>(), [&index(SECOND)]);

    // A cut in one folder is a cut of the whole selection.
    answer(&mut mapping, SECOND, definitions(), defined(vec![], false))?;
    let mut cut = view(&mapping);
    assert!(!cut.definitions("total", 5)?.complete);
    assert!(cut.open.is_empty(), "an answered lookup is not repeated");

    // A complete answer with nothing in it settles the name.
    answer(&mut mapping, SECOND, definitions(), defined(vec![], true))?;
    let found = view(&mapping).definitions("total", 5)?;
    assert!(found.complete);
    assert_eq!(found.inside, [site(FIRST, "a.rs")]);
    Ok(())
}

#[test]
fn a_path_in_two_folders_names_no_file() -> Result<()> {
    let request = request();
    let one = |folder| {
        MapEvidence::Path(PathMatch::Found(Found {
            items: vec![site(folder, "a.rs")],
            complete: true,
        }))
    };
    let mut mapping = mapping(&request);
    answer(&mut mapping, FIRST, place(), one(FIRST))?;
    // While the other folder is open, its copy cannot be ruled out, and a cut
    // there is no copy either.
    assert_eq!(view(&mapping).path("a.rs", None, 5)?, PathMatch::Cut);
    let cut = MapEvidence::Path(PathMatch::Cut);
    answer(&mut mapping, SECOND, place(), cut)?;
    assert_eq!(view(&mapping).path("a.rs", None, 5)?, PathMatch::Cut);
    answer(&mut mapping, SECOND, place(), one(SECOND))?;
    assert_eq!(view(&mapping).path("a.rs", None, 5)?, PathMatch::Copies);
    answer(
        &mut mapping,
        SECOND,
        place(),
        MapEvidence::Path(PathMatch::Absent),
    )?;
    assert_eq!(
        view(&mapping).path("a.rs", None, 5)?,
        PathMatch::Found(Found {
            items: vec![site(FIRST, "a.rs")],
            complete: true,
        })
    );
    Ok(())
}

#[test]
fn line_out_of_range_holds_only_for_one_admitted_file_with_no_cut_or_unread_folder() -> Result<()> {
    let request: ChangeMapRequest =
        serde_json::from_value(json!({"subject": {"kind": "target", "target": "a.rs:99"}}))?;
    let lookup = MapLookup::Path {
        path: "a.rs".into(),
        line: Some(99),
        max: 5,
    };
    let limit = || {
        MapEvidence::Path(PathMatch::LineOutOfRange {
            path: "a.rs".into(),
            total_lines: 4,
        })
    };
    let found = |folder| {
        MapEvidence::Path(PathMatch::Found(Found {
            items: vec![site(folder, "a.rs")],
            complete: true,
        }))
    };

    let mut mapping = mapping(&request);
    answer(&mut mapping, FIRST, lookup.clone(), limit())?;
    // Second folder still open -> Cut.
    assert_eq!(view(&mapping).path("a.rs", Some(99), 5)?, PathMatch::Cut);
    // Second folder cut -> Cut.
    answer(
        &mut mapping,
        SECOND,
        lookup.clone(),
        MapEvidence::Path(PathMatch::Cut),
    )?;
    assert_eq!(view(&mapping).path("a.rs", Some(99), 5)?, PathMatch::Cut);
    // Second folder also holds the file (Found or LineOutOfRange) -> Copies.
    answer(&mut mapping, SECOND, lookup.clone(), found(SECOND))?;
    assert_eq!(view(&mapping).path("a.rs", Some(99), 5)?, PathMatch::Copies);
    answer(&mut mapping, SECOND, lookup.clone(), limit())?;
    assert_eq!(view(&mapping).path("a.rs", Some(99), 5)?, PathMatch::Copies);
    // Second folder absent -> sole LineOutOfRange survives.
    answer(
        &mut mapping,
        SECOND,
        lookup,
        MapEvidence::Path(PathMatch::Absent),
    )?;
    assert_eq!(
        view(&mapping).path("a.rs", Some(99), 5)?,
        PathMatch::LineOutOfRange {
            path: "a.rs".into(),
            total_lines: 4,
        }
    );

    // An unread sibling folder suppresses line_out_of_range in the rules.
    let mut partial = self::mapping(&request);
    partial.unread(index(SECOND));
    let answer = mapped(&mut partial, |folder, _| {
        assert_eq!(folder, index(FIRST));
        limit()
    })?;
    assert_eq!(
        gaps(&answer)?,
        ["no_supporting_evidence coverage folder_status"]
    );
    Ok(())
}

#[test]
fn a_path_is_outside_only_when_there_is_one_excluded_copy() -> Result<()> {
    let request = request();
    for (first, second, expected) in [
        (PathMatch::Outside, PathMatch::Absent, PathMatch::Outside),
        (
            PathMatch::OutsideTwice,
            PathMatch::Absent,
            PathMatch::Absent,
        ),
        (
            PathMatch::OutsideTwice,
            PathMatch::Outside,
            PathMatch::Absent,
        ),
    ] {
        let mut mapping = mapping(&request);
        answer(&mut mapping, FIRST, place(), MapEvidence::Path(first))?;
        answer(&mut mapping, SECOND, place(), MapEvidence::Path(second))?;
        assert_eq!(view(&mapping).path("a.rs", None, 5)?, expected);
    }
    Ok(())
}

#[test]
fn a_silent_folder_is_asked_once_and_stays_disclosed() -> Result<()> {
    let request = request();
    let mut mapping = mapping(&request);
    answer(
        &mut mapping,
        FIRST,
        definitions(),
        defined(vec![site(FIRST, "a.rs")], true),
    )?;
    assert!(!view(&mapping).unread());
    mapping.unread(index(SECOND));
    let mut left = view(&mapping);
    left.definitions("total", 5)?;
    assert!(left.open.is_empty(), "a silent folder is not asked again");
    assert!(left.unread());
    // Its files are not evidence, and the other folder's still are.
    assert!(left.admits(&site(FIRST, "a.rs").citation));
    assert!(!left.admits(&site(SECOND, "a.rs").citation));
    Ok(())
}

/// A member of a value of unknown type stays an open call, with candidates only
/// when the selection has the name.
#[test]
fn a_call_on_a_value_of_unknown_type_stays_open() -> Result<()> {
    let request = request();
    let caller = site(FIRST, "a.rs");
    let lookup = MapLookup::Calls {
        definition: Box::new(caller.clone()),
        max: 16,
    };
    let call: Reference = Reference {
        site: airk_core::change_map::member::LineSite {
            subject: caller.subject.clone(),
            definition: None,
            file_role: FileRole::Source,
            language: "rust".into(),
            citation: caller.citation.clone(),
        },
        kind: UseKind::Call,
        written: "resolve".into(),
        binding: Binding::Member,
        guards: Vec::new(),
        guards_complete: true,
        field: None,
        link: None,
    };
    for (defined_there, expected) in [(false, Binding::Member), (true, Binding::Unproven)] {
        let mut mapping = mapping(&request);
        let named = MapLookup::Definitions {
            written: "resolve".into(),
            max: airk_core::change_map::member::DEFINITIONS_LOOKED_UP as u32,
        };
        let calls = MapEvidence::Calls(Found {
            items: vec![call.clone()],
            complete: true,
        });
        answer(&mut mapping, FIRST, lookup.clone(), calls)?;
        answer(
            &mut mapping,
            FIRST,
            named.clone(),
            defined(Vec::new(), true),
        )?;
        let there = if defined_there {
            vec![site(SECOND, "b.rs")]
        } else {
            Vec::new()
        };
        answer(&mut mapping, SECOND, named, defined(there, true))?;
        let found = view(&mapping).calls_in(&caller, 16)?;
        assert_eq!(found.items[0].binding, expected);
    }
    Ok(())
}

/// A selected place that nobody could prove is outside every folder of the
/// map, and the one definition that they hold is not the only one.
#[test]
fn a_place_that_cannot_be_proved_leaves_nothing_unique() -> Result<()> {
    let request = request();
    let run = |unproved: bool| -> Result<MapAnswer> {
        let mut mapping = mapping(&request);
        if unproved {
            mapping.unproved();
        }
        loop {
            match mapping.step(false)? {
                Ok(answer) => return Ok(answer),
                Err(open) => {
                    for asked in open {
                        let first = asked.index_id == index(FIRST);
                        let evidence = (asked.lookups.iter())
                            .map(|lookup| match lookup {
                                MapLookup::Definitions { .. } if first => {
                                    defined(vec![site(FIRST, "a.rs")], true)
                                }
                                MapLookup::Definitions { .. } => defined(Vec::new(), true),
                                MapLookup::Path { .. } => MapEvidence::Path(PathMatch::Absent),
                                MapLookup::References { .. } => MapEvidence::References {
                                    found: Found {
                                        items: Vec::new(),
                                        complete: true,
                                    },
                                    cited: Vec::new(),
                                    renamed_import: false,
                                    renamed_import_in_test: false,
                                    renamed_import_site: None,
                                },
                                MapLookup::Calls { .. } => MapEvidence::Calls(Found {
                                    items: Vec::new(),
                                    complete: true,
                                }),
                                MapLookup::Component { .. } => {
                                    MapEvidence::Component(ComponentOwner::Unsettled)
                                }
                            })
                            .collect();
                        mapping.answered(asked, REVISION.parse()?, evidence)?;
                    }
                }
            }
        }
    };
    let (whole, part) = (run(false)?, run(true)?);
    let unique = |answer: &MapAnswer| {
        !(answer.missing.iter()).any(|entry| entry.evidence == MissingKind::UniqueDefinition)
    };
    assert!(unique(&whole) && whole.stable);
    assert_eq!(whole.total, ResultTotal::Exact { count: 1 });
    assert!(!unique(&part) && !part.stable);
    assert_eq!(part.total, ResultTotal::AtLeast { count: 1 });
    Ok(())
}

/// The gaps of a map for which no folder that answers holds a definition.
/// `outside` is what each of the two folders says of the places that the
/// selection leaves out.
fn found_nowhere(subject: Value, silent: bool, outside: [PlacesOutside; 2]) -> Result<Value> {
    let request: ChangeMapRequest = serde_json::from_value(json!({"subject": subject}))?;
    let mut mapping = mapping(&request);
    if silent {
        mapping.unread(index(SECOND));
    }
    let answer = loop {
        match mapping.step(false)? {
            Ok(answer) => break answer,
            Err(open) => {
                for asked in open {
                    let evidence = (asked.lookups.iter())
                        .map(|lookup| match lookup {
                            MapLookup::Path { .. } => MapEvidence::Path(PathMatch::Absent),
                            _ => MapEvidence::Definitions(Definitions {
                                complete: true,
                                outside: outside[usize::from(asked.index_id == index(SECOND))],
                                ..Definitions::cut()
                            }),
                        })
                        .collect();
                    mapping.answered(asked, REVISION.parse()?, evidence)?;
                }
            }
        }
    };
    assert_eq!(
        serde_json::to_value(answer.total)?,
        json!({"kind": "unknown"})
    );
    assert!(answer.targets.is_empty());
    Ok(serde_json::to_value(answer.missing)?)
}

#[test]
fn a_silent_folder_may_hold_what_the_others_do_not() -> Result<()> {
    use PlacesOutside::{None as Nowhere, One, Several, Unproven};
    let gap = |gap: &str, evidence: &str, check: &str| json!([{"gap": gap, "evidence": evidence, "check": check}]);
    for subject in [
        json!({"kind": "target", "target": "total"}),
        json!({"kind": "target", "target": "src/total.rs"}),
        json!({"kind": "change", "change": "rename `total`"}),
    ] {
        assert_eq!(
            found_nowhere(subject.clone(), true, [Nowhere; 2])?,
            gap("no_supporting_evidence", "coverage", "folder_status"),
            "{subject}"
        );
        assert_eq!(
            found_nowhere(subject.clone(), false, [Nowhere; 2])?,
            gap("no_supporting_evidence", "definition", "qualify_target"),
            "{subject}"
        );
    }
    let named = json!({"kind": "target", "target": "total"});
    assert_eq!(
        found_nowhere(named.clone(), true, [One, Nowhere])?,
        gap("no_supporting_evidence", "coverage", "folder_status"),
    );
    assert_eq!(
        found_nowhere(named.clone(), false, [One, Nowhere])?,
        gap("outside_selection", "definition", "widen_selection"),
    );
    // Only a sum of exactly one is one place, and an unknown part has no sum.
    for outside in [
        [One, One],
        [Several, One],
        [One, Several],
        [Unproven, One],
        [One, Unproven],
    ] {
        assert_eq!(
            found_nowhere(named.clone(), false, outside)?,
            gap("no_supporting_evidence", "definition", "qualify_target"),
            "{outside:?}"
        );
    }
    Ok(())
}

#[test]
fn an_answer_that_fits_no_question_ends_the_map() -> Result<()> {
    let request = request();
    let refused = |mapping: &mut Mapping<'_>, folder: &str, revision: &str, evidence| {
        mapping
            .answered(
                Asked {
                    index_id: index(folder),
                    lookups: vec![definitions()],
                },
                revision.parse().unwrap(),
                evidence,
            )
            .unwrap_err()
            .to_string()
    };
    let mut mapping = mapping(&request);
    assert_eq!(
        refused(&mut mapping, FIRST, REVISION, vec![]),
        "a folder left a lookup unanswered"
    );
    assert_eq!(
        refused(
            &mut mapping,
            "idx_77777777777777777777777777777777",
            REVISION,
            vec![defined(vec![], true)],
        ),
        "a folder outside the selection answered"
    );
    assert_eq!(
        refused(
            &mut mapping,
            FIRST,
            REVISION,
            vec![MapEvidence::Component(ComponentOwner::Unsettled)],
        ),
        "an answer of another kind"
    );
    answer(&mut mapping, FIRST, definitions(), defined(vec![], true))?;
    assert_eq!(
        refused(&mut mapping, FIRST, LATER, vec![defined(vec![], true)]),
        "a folder answered from two publications"
    );
    Ok(())
}

/// Every request to a worker stays within its frame, whatever a map asks.
#[test]
fn many_questions_are_asked_in_batches_and_an_endless_one_never() -> Result<()> {
    let request = request();
    let mapping = mapping(&request);
    let mut view = view(&mapping);
    let long = |n: usize| format!("{n:02}{}", "x".repeat(4_000));
    for n in 0..20 {
        view.definitions(&long(n), 5)?;
    }
    let open: Vec<_> = view.open[&index(FIRST)].values().cloned().collect();
    assert_eq!(open.len(), 20);
    let (sent, unsent) = batches(open.clone(), MAX_LOOKUPS, MAX_ASK_BYTES)?;
    assert!(unsent.is_empty());
    assert_eq!(
        sent.len(),
        3,
        "eight questions of 4 KiB fit in 32 KiB less one"
    );
    for batch in &sent {
        assert!(serde_json::to_vec(batch)?.len() <= MAX_ASK_BYTES);
    }
    assert_eq!(sent.concat(), open, "none is lost and the order stays");
    assert_eq!(
        batches(open.clone(), 6, MAX_ASK_BYTES)?.0.len(),
        4,
        "20 questions, at most 6 at once"
    );

    // Beside a large selection there is less room, and what has none is told.
    let (sent, unsent) = batches(open.clone(), MAX_LOOKUPS, 9_000)?;
    assert_eq!((sent.len(), unsent.len()), (10, 0));
    let (sent, unsent) = batches(open, MAX_LOOKUPS, 4_000)?;
    assert_eq!((sent.len(), unsent.len()), (0, 20));

    let endless = "y".repeat(MAX_ASK_BYTES);
    assert!(!view.definitions(&endless, 5)?.complete);
    assert_eq!(view.open[&index(FIRST)].len(), 20);
    Ok(())
}

/// Run the rules to their end, with one answer for each question.
fn mapped(
    mapping: &mut Mapping<'_>,
    mut reply: impl FnMut(IndexId, &MapLookup) -> MapEvidence,
) -> Result<MapAnswer> {
    loop {
        match mapping.step(false)? {
            Ok(answer) => return Ok(answer),
            Err(open) => {
                for asked in open {
                    let evidence = (asked.lookups.iter())
                        .map(|lookup| reply(asked.index_id, lookup))
                        .collect();
                    mapping.answered(asked, REVISION.parse()?, evidence)?;
                }
            }
        }
    }
}

/// `total` is defined once in the first folder and used nowhere.
fn alone(folder: IndexId, lookup: &MapLookup) -> MapEvidence {
    let own = folder == index(FIRST);
    match lookup {
        MapLookup::Definitions { .. } => {
            defined(own.then(|| site(FIRST, "a.rs")).into_iter().collect(), true)
        }
        MapLookup::Path { .. } => MapEvidence::Path(PathMatch::Absent),
        MapLookup::References { .. } => MapEvidence::References {
            found: Found {
                items: Vec::new(),
                complete: true,
            },
            cited: Vec::new(),
            renamed_import: false,
            renamed_import_in_test: false,
            renamed_import_site: None,
        },
        MapLookup::Calls { .. } => MapEvidence::Calls(Found {
            items: Vec::new(),
            complete: true,
        }),
        MapLookup::Component { at } => {
            MapEvidence::Component(ComponentOwner::Component(at.clone()))
        }
    }
}

fn gaps(answer: &MapAnswer) -> Result<Vec<String>> {
    answer
        .missing
        .iter()
        .map(|missing| {
            let missing = serde_json::to_value(missing)?;
            Ok(format!(
                "{} {} {}",
                missing["gap"].as_str().unwrap_or_default(),
                missing["evidence"].as_str().unwrap_or_default(),
                missing["check"].as_str().unwrap_or_default()
            ))
        })
        .collect()
}

/// A folder without an answer may hold the same name, so the one that is known
/// starts the map and is not called the only one. A trace needs the only one.
#[test]
fn a_start_beside_a_silent_folder_is_not_the_only_one() -> Result<()> {
    let only = "no_supporting_evidence unique_definition folder_status".to_owned();
    let request = request();
    let mut whole = mapping(&request);
    let answer = mapped(&mut whole, alone)?;
    assert_eq!(answer.relationships.len(), 1);
    assert_eq!(serde_json::to_value(answer.total)?["kind"], "exact");
    assert!(!gaps(&answer)?.contains(&only));

    let mut part = mapping(&request);
    part.unread(index(SECOND));
    let answer = mapped(&mut part, alone)?;
    assert_eq!(answer.relationships.len(), 1, "what is known stays");
    assert_eq!(serde_json::to_value(answer.total)?["kind"], "at_least");
    assert!(!answer.stable && gaps(&answer)?.contains(&only));

    let trace: ChangeMapRequest = serde_json::from_value(json!({
        "subject": {"kind": "target", "target": "total"}, "focus": "trace",
    }))?;
    let mut part = mapping(&trace);
    part.unread(index(SECOND));
    let answer = mapped(&mut part, alone)?;
    assert!(answer.relationships.is_empty());
    Ok(())
}

/// Time for lookups can end after one round. What a folder said in it starts
/// the map, and its later questions are cuts.
#[test]
fn one_round_of_answers_is_enough_to_start_beside_a_stalled_folder() -> Result<()> {
    let request = request();
    let mut mapping = mapping(&request);
    for asked in mapping.step(false)?.err().unwrap() {
        if asked.index_id == index(SECOND) {
            mapping.unread(asked.index_id);
            continue;
        }
        let evidence = (asked.lookups.iter())
            .map(|lookup| alone(asked.index_id, lookup))
            .collect();
        mapping.answered(asked, REVISION.parse()?, evidence)?;
    }
    let answer = mapping.step(true)?.unwrap();
    assert_eq!(
        answer
            .targets
            .iter()
            .map(|target| &target.at)
            .collect::<Vec<_>>(),
        [&at(FIRST, "a.rs")]
    );
    assert!(!answer.stable);
    assert_ne!(serde_json::to_value(answer.total)?["kind"], "exact");
    assert!(gaps(&answer)?.contains(&"budget coverage narrow_request".to_owned()));
    Ok(())
}

/// One folder defined the name, one stalled and one was never asked. What the
/// first one said stays, and nothing about it is the only one or the whole.
#[test]
fn a_definition_stays_beside_a_stalled_and_an_unasked_folder() -> Result<()> {
    for focus in [json!(null), json!("trace")] {
        let request: ChangeMapRequest = serde_json::from_value(json!({
            "subject": {"kind": "target", "target": "total"}, "focus": focus,
        }))?;
        let mut mapping = of_folders(&request, &[FIRST, SECOND, THIRD]);
        for asked in mapping.step(false)?.err().unwrap() {
            if asked.index_id == index(SECOND) {
                mapping.unread(asked.index_id);
            } else if asked.index_id == index(FIRST) {
                let evidence = (asked.lookups.iter())
                    .map(|lookup| alone(asked.index_id, lookup))
                    .collect();
                mapping.answered(asked, REVISION.parse()?, evidence)?;
            }
        }
        let answer = mapping.step(true)?.unwrap();
        let targets: Vec<_> = answer.targets.iter().map(|target| &target.at).collect();
        assert_eq!(targets, [&at(FIRST, "a.rs")]);
        // A trace needs the only one.
        assert_eq!(answer.relationships.len(), usize::from(focus.is_null()));
        assert_ne!(serde_json::to_value(answer.total)?["kind"], "exact");
        assert!(!answer.stable && !answer.continues(0, 1));
        for gap in [
            "budget unique_definition qualify_target",
            "budget coverage narrow_request",
        ] {
            assert!(gaps(&answer)?.contains(&gap.to_owned()), "{gap}");
        }
    }
    Ok(())
}

/// A path that one folder holds and another could not look up names no file
/// for certain, and no copy either.
#[test]
fn a_path_beside_a_cut_is_no_copy_and_no_start() -> Result<()> {
    let request: ChangeMapRequest =
        serde_json::from_value(json!({"subject": {"kind": "target", "target": "src/a.rs"}}))?;
    let mut mapping = mapping(&request);
    let answer = mapped(&mut mapping, |folder, _| {
        MapEvidence::Path(if folder == index(FIRST) {
            PathMatch::Found(Found {
                items: vec![site(FIRST, "src/a.rs")],
                complete: true,
            })
        } else {
            PathMatch::Cut
        })
    })?;
    assert!(answer.targets.is_empty() && !answer.stable);
    assert_eq!(
        gaps(&answer)?,
        [
            "budget unique_definition qualify_target",
            "budget coverage narrow_request"
        ]
    );
    Ok(())
}

/// A module that only the end of a path agrees with proves nothing.
#[test]
fn a_module_that_only_a_path_suggests_starts_nothing() -> Result<()> {
    let request = request();
    let mut mapping = mapping(&request);
    let answer = mapped(&mut mapping, |folder, lookup| match alone(folder, lookup) {
        MapEvidence::Definitions(found) => MapEvidence::Definitions(Definitions {
            proven: false,
            ..found
        }),
        other => other,
    })?;
    assert!(answer.targets.is_empty() && answer.relationships.is_empty());
    assert_eq!(
        gaps(&answer)?,
        ["ambiguous unique_definition qualify_target"]
    );
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! Who learns what of the generated files that a scan left out.
use super::*;
use ReadAudience::{Agent, Owner};
use airk_core::{
    evidence_read::MemberOperation,
    generated_files::{FolderReason, JudgedFolder},
    identity::{Incarnation, Sha256Digest},
    index_catalog::IndexId,
    location_tree::TreeRoot,
    scoped_reads::{MemberSelection, ReadArm},
};

fn at(root: u8, path: &str) -> Location {
    Location {
        index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([root; 16])),
        path: path.into(),
    }
}

/// The primary root 3 with 60 logs in `runs/log` and 70 in `calls`, and the root
/// 4 with 50 in `log`.
fn left_out() -> BTreeMap<SourceRootId, JudgedFiles> {
    let digest = Some(Sha256Digest::from_bytes([7; 32]));
    [
        (3, &[("runs/log", 60), ("calls", 70)][..]),
        (4, &[("log", 50)]),
    ]
    .map(|(root, folders)| {
        let folders = folders.iter().map(|(path, files)| JudgedFolder {
            path: (*path).into(),
            reason: FolderReason::GeneratedFiles,
            files: *files,
            source_bytes: 1,
        });
        let judged = JudgedFiles::of(digest, folders.collect()).unwrap();
        (at(root, "").source_root_id, judged)
    })
    .into()
}

fn selection(selected: &[(u8, &str)]) -> MemberSelection {
    MemberSelection {
        index_id: at(3, "").index_id,
        arms: selected
            .iter()
            .map(|(root, path)| ReadArm::below(at(*root, path)))
            .collect(),
        exclude: Vec::new(),
        withheld: Vec::new(),
    }
}

/// A folder with the primary root 3 and the root 4, whose alias is `notes`.
fn member(audience: ReadAudience, selected: &[(u8, &str)]) -> EvidenceMember {
    EvidenceMember {
        audience,
        index_id: at(3, "").index_id,
        roots: [(3, vec![]), (4, vec!["notes".to_owned()])]
            .map(|(root, aliases)| TreeRoot {
                source_root_id: at(root, "").source_root_id,
                aliases,
            })
            .into(),
        selection: selection(selected),
        included: Vec::new(),
        excluded: Vec::new(),
        repositories: Vec::new(),
        refresh: None,
        operation: MemberOperation::Locate {
            at: Vec::new(),
            files: false,
        },
    }
}

/// `None` for no gap, and the count that the gap has. The reader may read the
/// whole folder, less what is withheld in it.
fn asked(
    member: &EvidenceMember,
    judged: &BTreeMap<SourceRootId, JudgedFiles>,
    (restricts, older): (bool, bool),
) -> Option<Option<u64>> {
    let mut base = selection(WHOLE);
    base.withheld = member.selection.withheld.clone();
    asked_in(&base, member, judged, (restricts, older), true)
}

fn asked_in(
    base: &MemberSelection,
    member: &EvidenceMember,
    judged: &BTreeMap<SourceRootId, JudgedFiles>,
    (restricts, older): (bool, bool),
    on: bool,
) -> Option<Option<u64>> {
    let inside = |outer: &Location, path: &str| {
        let own = own_spelling(&member.roots, outer).unwrap_or_default();
        if own.is_empty() || own == "." {
            !path.starts_with('@')
        } else {
            path == own || path.starts_with(&format!("{own}/"))
        }
    };
    let selection = &member.selection;
    let left_out = LeftOut {
        on,
        older,
        judged: &|| Ok(judged.clone()),
    };
    let gap = gap(member, base, restricts, &left_out, |path| {
        let removed = selection.exclude.iter().chain(&selection.withheld);
        selection
            .arms
            .iter()
            .any(|arm| inside(&arm.include.at, path))
            && !removed.clone().any(|at| inside(at, path))
    })
    .unwrap();
    match gap {
        None => None,
        Some(CoverageGap::GeneratedFiles { index_id, files }) => {
            assert_eq!(index_id, member.index_id);
            Some(files)
        }
        Some(other) => panic!("another gap: {other:?}"),
    }
}

const WHOLE: &[(u8, &str)] = &[(3, ""), (4, "")];
const PRESENT: (bool, bool) = (false, false);

#[test]
fn a_gap_counts_the_files_of_the_selection() {
    let judged = left_out();
    for audience in [Owner, Agent] {
        for (selected, expected) in [
            (WHOLE, Some(Some(180))),
            (&[(3, "")], Some(Some(130))),
            (&[(3, "runs")], Some(Some(60))),
            (&[(3, "runs"), (4, "log")], Some(Some(110))),
            (&[(3, "src")], None),
            (&[(3, "runs/logs")], None),
            // Inside of a judged folder the number is not known.
            (&[(3, "runs/log/today")], Some(None)),
        ] {
            assert_eq!(
                asked(&member(audience, selected), &judged, PRESENT),
                expected,
                "{selected:?}"
            );
        }
    }
    let mut narrowed = member(Owner, WHOLE);
    narrowed.selection.exclude = vec![at(3, "calls")];
    assert_eq!(asked(&narrowed, &judged, PRESENT), Some(Some(110)));
    narrowed.selection.exclude = vec![at(3, "calls/old")];
    assert_eq!(asked(&narrowed, &judged, PRESENT), Some(None));
    narrowed.selection.exclude = vec![at(3, ""), at(4, "log")];
    assert_eq!(asked(&narrowed, &judged, PRESENT), None);
}

#[test]
fn a_suggestion_is_no_gap_because_its_files_are_in_the_index() {
    let mut judged = left_out();
    for judged in judged.values_mut() {
        judged.left_out_by = None;
    }
    assert_eq!(asked(&member(Owner, WHOLE), &judged, PRESENT), None);
    assert_eq!(
        asked(&member(Owner, WHOLE), &BTreeMap::new(), PRESENT),
        None
    );
}

#[test]
fn a_list_of_an_older_setting_or_a_cut_one_proves_no_count() {
    let mut judged = left_out();
    assert_eq!(
        asked(&member(Owner, WHOLE), &judged, (false, true)),
        Some(None)
    );
    // The totals of a source folder are complete, also if its list is cut.
    let primary = judged.get_mut(&at(3, "").source_root_id).unwrap();
    primary.folders.remove(0);
    assert!(primary.is_truncated());
    assert_eq!(
        asked(&member(Owner, WHOLE), &judged, PRESENT),
        Some(Some(180))
    );
    for narrow in ["src", "runs"] {
        assert_eq!(
            asked(&member(Owner, &[(3, narrow)]), &judged, PRESENT),
            Some(None),
            "`{narrow}` may hold a folder that the list does not name"
        );
    }
}

/// The list says nothing of the readable part that does not also depend on the
/// rest, so it is not opened.
#[test]
fn a_limited_agent_learns_only_that_the_rule_is_on() {
    let judged = left_out();
    // Other files below `private` can push every readable folder out of the
    // list, add folders to it, cut it, or leave no list at all.
    let mut cut = judged.clone();
    let primary = cut.get_mut(&at(3, "").source_root_id).unwrap();
    primary.folders.retain(|folder| folder.path != "calls");
    assert!(primary.is_truncated());
    let hidden = [judged, cut, BTreeMap::new()];
    let withheld = |places: &[(u8, &str)]| {
        let mut base = selection(WHOLE);
        base.withheld = places.iter().map(|(root, path)| at(*root, path)).collect();
        base
    };
    let mut excluded = selection(WHOLE);
    excluded.exclude = vec![at(3, "private")];
    let mut repository = selection(WHOLE);
    for arm in &mut repository.arms {
        arm.include.repository = Some(arm.include.at.clone());
    }
    for (base, restricts) in [
        (withheld(&[(3, "private")]), false),
        (withheld(&[(3, "runs"), (3, "calls"), (4, "")]), false),
        // A group that holds only a part, without any denial.
        (selection(&[(3, "calls"), (4, "")]), false),
        (excluded, false),
        (repository, false),
        (selection(WHOLE), true),
    ] {
        for selected in [&[(3, "calls")][..], &[(3, "calls/today")], &[(3, "src")]] {
            let mut agent = member(Agent, selected);
            agent.selection.withheld = base.withheld.clone();
            for judged in &hidden {
                for older in [false, true] {
                    for (on, expected) in [(true, Some(None)), (false, None)] {
                        assert_eq!(
                            asked_in(&base, &agent, judged, (restricts, older), on),
                            expected,
                            "{base:?} {selected:?}"
                        );
                    }
                }
            }
        }
    }
    // Nothing is hidden in the only source folder that this one selects.
    let base = withheld(&[(4, "log")]);
    let mut agent = member(Agent, &[(3, "")]);
    agent.selection.withheld = base.withheld.clone();
    assert_eq!(
        asked_in(&base, &agent, &hidden[0], PRESENT, true),
        Some(Some(130))
    );
    // An owner is never limited, also not by the source policy.
    assert_eq!(
        asked(&member(Owner, WHOLE), &hidden[0], (true, false)),
        Some(Some(180))
    );
}

/// The arm of a whole repository does not hold the repositories inside it.
#[test]
fn a_folder_counts_only_if_an_arm_without_a_repository_holds_it() {
    let judged = left_out();
    let mut owner = member(Owner, &[(3, "runs"), (3, "src")]);
    owner.selection.arms[0].include.repository = Some(at(3, "runs"));
    assert_eq!(asked(&owner, &judged, PRESENT), Some(None));
    owner.selection.arms[0].include.repository = None;
    assert_eq!(asked(&owner, &judged, PRESENT), Some(Some(60)));
}

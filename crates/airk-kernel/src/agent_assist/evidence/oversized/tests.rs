// SPDX-License-Identifier: Apache-2.0
//! Who learns what of the folders that were left out for the size.
use super::*;
use ReadAudience::{Agent, Owner};
use airk_core::{
    evidence_read::MemberOperation,
    identity::Incarnation,
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope},
    location_tree::TreeRoot,
    scoped_reads::{MemberSelection, ReadArm},
    size_exclusions::{SizeExclusion, SizeLimit},
    source_policy::DenyReason,
};

fn at(root: u8, path: &str) -> Location {
    Location {
        index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([root; 16])),
        path: path.into(),
    }
}

/// `bytes` is 0 for an exclusion of the user.
fn rule(id: u8, root: u8, path: &str, bytes: u64) -> DenyRule {
    let size = (bytes > 0).then_some(SizeExclusion {
        limit: SizeLimit::SourceBytes,
        allowed: 100,
        measured: 200,
        source_bytes: bytes,
        files: 1,
        extracted_bytes: None,
    });
    DenyRule {
        source_root_id: at(root, "").source_root_id,
        kind: PathScope::Subtree,
        path: path.into(),
        rule_id: DenyId::from_identity(Incarnation::from_bytes([id; 16])),
        reason: size.map_or(DenyReason::Trim, |_| DenyReason::Size),
        created_epoch: CatalogRevision::INITIAL,
        size,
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
        selection: MemberSelection {
            index_id: at(3, "").index_id,
            arms: selected
                .iter()
                .map(|(root, path)| ReadArm::below(at(*root, path)))
                .collect(),
            exclude: Vec::new(),
            withheld: Vec::new(),
        },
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

/// The gap, with the selection compiled as far as these two roots need it.
fn asked(member: &EvidenceMember, rules: &[DenyRule]) -> Option<CoverageGap> {
    let inside = |outer: &Location, path: &str| {
        let own = own_spelling(&member.roots, outer).unwrap_or_default();
        if own.is_empty() || own == "." {
            !path.starts_with('@')
        } else {
            path == own || path.starts_with(&format!("{own}/"))
        }
    };
    let selection = &member.selection;
    gap(member, &rules.iter().collect::<Vec<_>>(), |path| {
        selection
            .arms
            .iter()
            .any(|arm| inside(&arm.include.at, path))
            && !selection
                .exclude
                .iter()
                .chain(&selection.withheld)
                .any(|at| inside(at, path))
    })
}

fn told(folders: u64, paths: &[&str]) -> Option<CoverageGap> {
    Some(CoverageGap::LeftOutForSize {
        index_id: at(3, "").index_id,
        folders: Some(folders),
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
    })
}

fn untold() -> Option<CoverageGap> {
    Some(CoverageGap::LeftOutForSize {
        index_id: at(3, "").index_id,
        folders: None,
        paths: Vec::new(),
    })
}

const WHOLE: &[(u8, &str)] = &[(3, ""), (4, "")];

#[test]
fn the_largest_folders_are_named_first_and_an_exclusion_of_the_user_never() {
    let rules = [
        rule(1, 3, "a", 10),
        rule(2, 3, "private", 0),
        rule(3, 4, "b", 50),
        rule(4, 3, "c", 30),
        rule(5, 3, "d", 20),
        rule(6, 3, "e", 40),
    ];
    for audience in [Owner, Agent] {
        assert_eq!(
            asked(&member(audience, WHOLE), &rules),
            told(5, &["@notes/b", "e", "c", "d"])
        );
        assert_eq!(asked(&member(audience, WHOLE), &rules[1..2]), None);
    }
}

#[test]
fn only_a_folder_inside_or_around_the_selection_is_a_gap() {
    let rules = [rule(1, 3, "testdata/runs", 50), rule(2, 4, "big", 70)];
    for (selected, expected) in [
        (&[(3, "src")][..], None),
        (&[(3, "testdata")], told(1, &["testdata/runs"])),
        (&[(3, "testdata/runs/one")], told(1, &["testdata/runs"])),
        (&[(3, "testdata/runs-old")], None),
        (&[(4, "")], told(1, &["@notes/big"])),
        (WHOLE, told(2, &["@notes/big", "testdata/runs"])),
    ] {
        assert_eq!(asked(&member(Owner, selected), &rules), expected);
    }
}

/// An agent from which something is withheld learns that something was left out
/// of what it may read, and nothing more. A folder that is withheld from it is
/// not even that. One that only narrows its request learns the names in it.
#[test]
fn an_agent_from_which_something_is_withheld_learns_no_name_and_no_number() {
    let rules = [rule(1, 3, "testdata", 50)];
    let narrowed = member(Agent, &[(3, "testdata")]);
    assert_eq!(asked(&narrowed, &rules), told(1, &["testdata"]));
    assert_eq!(asked(&member(Agent, &[(3, "src")]), &rules), None);
    let mut withheld = member(Agent, WHOLE);
    withheld.selection.withheld = vec![at(4, "private")];
    assert_eq!(asked(&withheld, &rules), untold());
    withheld.selection.withheld = vec![at(3, "testdata")];
    assert_eq!(asked(&withheld, &rules), None);
    // A selection inside a folder that was left out and is withheld.
    let mut inside = member(Agent, &[(3, "testdata/runs")]);
    inside.selection.withheld = vec![at(3, "testdata")];
    assert_eq!(asked(&inside, &rules), None);
}

#[test]
fn a_folder_that_the_request_excludes_is_no_gap() {
    let rules = [rule(1, 3, "testdata", 50)];
    let mut narrowed = member(Owner, WHOLE);
    narrowed.selection.exclude = vec![at(3, "testdata")];
    assert_eq!(asked(&narrowed, &rules), None);
    narrowed.selection.exclude = vec![at(3, "testdata/runs")];
    assert_eq!(asked(&narrowed, &rules), told(1, &["testdata"]));
}

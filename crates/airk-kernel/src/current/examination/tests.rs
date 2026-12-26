// SPDX-License-Identifier: Apache-2.0
//! Which root an observation belongs to. A root is never guessed.
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, DenyId, IndexId},
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourceRoot},
};

fn id(byte: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn listed(rows: &[(u8, &str)]) -> Vec<SourceDescriptor> {
    rows.iter()
        .map(|(byte, root)| SourceDescriptor {
            source_root_id: id(*byte),
            original_root: (*root).into(),
        })
        .collect()
}

fn policy(rows: &[(u8, &str)], excluded: Option<u8>) -> SourcePolicy {
    SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
        owner_binding: Sha256Digest::from_bytes([2; 32]),
        namespace: "collections-1.4".into(),
        collection: "fixture".into(),
        epoch: CatalogRevision::INITIAL,
        roots: rows
            .iter()
            .enumerate()
            .map(|(position, (byte, root))| SourceRoot {
                id: id(*byte),
                canonical_path: (*root).into(),
                aliases: vec![],
                owner: position == 0,
            })
            .collect(),
        positive_includes: None,
        denies: excluded
            .map(|byte| DenyRule {
                source_root_id: id(byte),
                kind: PathScope::Subtree,
                path: String::new(),
                rule_id: DenyId::from_identity(Incarnation::from_bytes([3; 16])),
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            })
            .into_iter()
            .collect(),
        generated_files: None,
    }
}

fn observation(roots: &[(&str, &str)]) -> ScanObservation {
    let mut observation = ScanObservation::default();
    for (alias, root) in roots {
        observation.roots.insert((*alias).into(), (*root).into());
        observation
            .examined
            .insert((*alias).into(), Default::default());
    }
    observation
}

fn roots(examined: &BTreeMap<SourceRootId, Examined<'_>>) -> Vec<SourceRootId> {
    examined.keys().copied().collect()
}

#[test]
fn a_root_has_an_id_only_where_catalog_and_policy_agree_on_its_path() {
    let scanned = observation(&[("", "/a"), ("docs", "/d")]);
    let both = listed(&[(1, "/a"), (2, "/d")]);
    assert_eq!(
        roots(&examined_sources(&scanned, &both, None)),
        [id(1), id(2)]
    );
    // The catalog names another path, or no path at all.
    let moved = listed(&[(1, "/a"), (2, "/old-d")]);
    assert_eq!(roots(&examined_sources(&scanned, &moved, None)), [id(1)]);
    assert_eq!(roots(&examined_sources(&scanned, &[], None)), []);
    // Only the policy knows a root: a local collection has neither.
    let bound = policy(&[(1, "/a"), (2, "/d")], None);
    assert_eq!(
        roots(&examined_sources(&scanned, &[], Some(&bound))),
        [id(1), id(2)]
    );
    // They disagree about the ID of the same path.
    let other = policy(&[(1, "/a"), (9, "/d")], None);
    assert_eq!(
        roots(&examined_sources(&scanned, &both, Some(&other))),
        [id(1)]
    );
    // A path compares exactly, in its stored spelling.
    let spelled = listed(&[(1, "/A"), (2, "/d/")]);
    assert_eq!(roots(&examined_sources(&scanned, &spelled, None)), []);
}

#[test]
fn a_wholly_excluded_root_is_never_counted_as_unexamined() {
    let bound = policy(&[(1, "/a"), (2, "/d")], Some(2));
    assert!(wholly_excluded(Some(&bound), id(2)));
    assert!(!wholly_excluded(Some(&bound), id(1)));
    assert!(!wholly_excluded(None, id(2)));
    let narrower = SourcePolicy {
        denies: vec![DenyRule {
            path: "private".into(),
            ..policy(&[(1, "/a")], Some(1)).denies[0].clone()
        }],
        ..policy(&[(1, "/a")], None)
    };
    assert!(!wholly_excluded(Some(&narrower), id(1)));
}

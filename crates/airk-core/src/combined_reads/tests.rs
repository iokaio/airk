// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::{
    identity::{Incarnation, RevisionToken},
    index_catalog::{CatalogRevision, Membership, PathScope},
};
use serde_json::json;

#[test]
fn exhausted_worker_refusal_has_only_public_restart_guidance() {
    let private = json!({
        "code": "worker_start_exhausted",
        "message": "Private worker message",
        "retryable": true,
        "query_submitted": true
    });
    assert_eq!(
        super::agent_evidence::sanitize_agent_member_error(&private, &[]),
        json!({"error": {
            "code": "worker_start_exhausted",
            "message": "Review the project worker startup log, then use Restart project to retry.",
            "retryable": false,
            "query_submitted": false
        }})
    );
}

#[test]
fn member_error_detail_requires_a_canonical_path_in_the_admitted_source_scope() {
    use super::agent_evidence::sanitize_agent_member_error;

    let scope = [atom("api", PathScope::Subtree)];
    let private = |root, path| {
        json!({
            "code": "scope_refused",
            "detail": {"source_root_id": root, "source_relative_path": path},
        })
    };
    let valid = private(root(1), "api/probe.rs");
    assert_eq!(
        sanitize_agent_member_error(&valid, &scope)["error"]["detail"],
        valid["detail"],
    );
    for input in [
        private(root(2), "api/probe.rs"),
        private(root(1), "api-other/probe.rs"),
        private(root(1), "api/../private.txt"),
        private(root(1), "/api/probe.rs"),
        private(root(1), "api/line\nbreak"),
    ] {
        let error = sanitize_agent_member_error(&input, &scope);
        assert_eq!(error["error"]["code"], "scope_refused");
        assert!(error["error"].get("detail").is_none(), "{input}");
    }
}

fn project(n: u8) -> QueryProjectId {
    QueryProjectId::from_identity(Incarnation::from_bytes([n; 16]))
}
fn index(n: u8) -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([n; 16]))
}
fn root(n: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([n; 16]))
}
fn atom(path: &str, kind: PathScope) -> ScopeAtom {
    ScopeAtom {
        source_root_id: root(1),
        kind,
        path: path.into(),
    }
}
fn member(p: u8, i: u8, path: &str) -> GrantedMembership {
    GrantedMembership {
        membership: Membership {
            project_id: project(p),
            index_id: index(i),
            revision: CatalogRevision::INITIAL,
            scope: vec![atom(path, PathScope::Subtree)],
        },
        source_revision: CatalogRevision::INITIAL,
        policy_epoch: 0,
        policy_digest: None,
    }
}
/// The current memberships a window selection resolves against.
fn frozen(memberships: Vec<GrantedMembership>) -> Vec<GrantedMembership> {
    memberships
}
fn window() -> crate::scoped_reads::ScopeSelectionObservation {
    crate::scoped_reads::ScopeSelectionObservation {
        owner: crate::scoped_reads::SelectionOwnerKind::Window,
        scope_identity: Sha256Digest::from_bytes([0x0c; 32]),
        catalog_revision: CatalogRevision::try_from(5_u64).unwrap(),
    }
}
/// Test shorthand: resolve against `memberships` under the window selection.
trait ResolveWindow {
    fn resolve(&self, memberships: &[GrantedMembership]) -> Result<ResolvedSelection>;
}
impl ResolveWindow for QuerySelection {
    fn resolve(&self, memberships: &[GrantedMembership]) -> Result<ResolvedSelection> {
        self.resolve_selection(memberships, window())
    }
}
fn selection(project_ids: Vec<QueryProjectId>, index_ids: Option<Vec<IndexId>>) -> QuerySelection {
    QuerySelection {
        project_ids,
        index_ids,
        member_availability: MemberAvailability::Report,
    }
}

#[test]
fn recommendations_narrow_disjoint_prefixes_and_cover_all_decision_rows() -> Result<()> {
    use recommendations::{Situation, project as advise, select};
    let available = selection(vec![project(1), project(2)], None).resolve(&frozen(vec![
        member(1, 1, "app"),
        member(2, 1, "shared"),
        member(2, 2, "specs"),
    ]))?;
    let selected = select(
        &available,
        Some(&selection(vec![project(1)], Some(vec![index(1)]))),
    )?;
    assert_eq!(
        selected.members[0].scope,
        vec![atom("app", PathScope::Subtree)]
    );
    assert!(
        select(
            &available,
            Some(&selection(vec![project(1)], Some(vec![index(2)])))
        )
        .is_err()
    );
    assert!(
        select(
            &available,
            Some(&selection(vec![project(3)], Some(vec![index(1)])))
        )
        .is_err()
    );
    for (situation, action) in [
        (Situation::Keep, "keep_layout"),
        (Situation::Reuse, "review_reuse"),
        (Situation::FocusedTask, "use_query_scope"),
        (Situation::SharedDependencies, "use_query_scope"),
        (Situation::DifferentLifecycles, "use_query_scope"),
        (Situation::Overlap, "review_reuse"),
        (Situation::IrrelevantPath, "use_query_scope"),
        (Situation::NeverIndexPath, "removal_pending"),
    ] {
        let result = advise(&available, &selected, &[], &[], situation, 100)?;
        assert_eq!(result["cards"][0]["action"], action);
        let guidance = result["cards"][0]["tradeoff"].as_str().unwrap();
        assert!(!guidance.contains("until P10") && !guidance.contains("pending P10"));
        if situation == Situation::NeverIndexPath {
            assert!(guidance.contains("separate native review"));
            assert!(guidance.contains("Advice does not prepare or apply"));
        }
        if situation == Situation::DifferentLifecycles {
            assert!(guidance.contains("advice does not set one up"));
        }
        assert_eq!(result["omitted_index_ids"], json!([index(2)]));
        assert_eq!(result["available"][0]["readiness"]["state"], "unknown");
        assert_eq!(result["limits"]["source_scans"], 0);
        assert_eq!(result["cards"].as_array().unwrap().len(), 3);
        assert_eq!(result["library_coverage"], "connection_only");
    }
    for invalid in [
        json!({"view":"projects","situation":"keep"}),
        json!({"view":"recommendations","selection":{"project_ids":[project(1)]}}),
        json!({"view":"recommendations","selection":{"project_ids":[project(1)],"index_ids":[]}}),
        json!({"view":"recommendations","project_id":project(1)}),
        json!({"view":"recommendations","cursor":"old"}),
        json!({"view":"recommendations","limit":1}),
        json!({"view":"recommendations","situation":null}),
    ] {
        assert!(
            serde_json::from_value::<query_scope::QueryScopeArgs>(invalid)
                .map_err(anyhow::Error::from)
                .and_then(|args| args.validate())
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn recommendations_match_query_selection_with_unused_selected_projects() -> Result<()> {
    let frozen = frozen(vec![member(1, 1, "app"), member(2, 2, "specs")]);
    let available = selection(vec![project(1), project(2)], None).resolve(&frozen)?;
    let choice = selection(vec![project(1), project(2)], Some(vec![index(1)]));
    let expected = choice.resolve(&frozen)?;
    let selected = recommendations::select(&available, Some(&choice))?;
    assert_eq!(selected, expected);
    // The same valid selection can itself be the connection's frozen subset.
    recommendations::project(
        &expected,
        &expected,
        &[],
        &[],
        recommendations::Situation::Keep,
        100,
    )?;
    assert_eq!(selected.project_ids, vec![project(1), project(2)]);
    assert_eq!(selected.members.len(), 1);
    Ok(())
}
fn envelope(sequence: u64, revision: u8) -> RevisionEnvelope {
    RevisionEnvelope::new(
        "fixture".into(),
        RevisionToken {
            incarnation: Incarnation::from_bytes([1; 16]),
            generation: sequence,
            revision: Sha256Digest::from_bytes([revision; 32]),
        },
    )
}
fn vector(generations: [u64; 2]) -> PublicationVector {
    PublicationVector {
        authority: Sha256Digest::from_bytes([3; 32]),
        observed_from_unix_ms: 10,
        observed_to_unix_ms: 20,
        members: generations
            .into_iter()
            .enumerate()
            .map(|(n, sequence)| MemberPublication {
                index_id: index(n as u8 + 1),
                state: PublicationObservation::Published,
                publication: Some(envelope(sequence, sequence as u8)),
            })
            .collect(),
    }
}

#[test]
fn closed_selectors_reject_mixed_legacy_null_empty_duplicates_and_unknowns() -> Result<()> {
    for invalid in [
        json!({"project":"a".repeat(64),"project_ids":[project(1)]}),
        json!({"index_ids":[index(1)]}),
        json!({"project_ids":[project(1)],"index_ids":null}),
        json!({"project_ids":[project(1)],"member_availability":"best_effort"}),
        json!({"project_ids":[project(1)],"unknown":true}),
    ] {
        assert!(serde_json::from_value::<QuerySelection>(invalid).is_err());
    }
    for invalid in [
        selection(vec![], None),
        selection(vec![project(1); 2], None),
        selection(vec![project(1)], Some(vec![])),
        selection(vec![project(1)], Some(vec![index(1); 2])),
        selection((0..33).map(project).collect(), None),
    ] {
        assert!(invalid.validate().is_err());
    }
    let snapshot = frozen(vec![member(1, 1, "src"), member(2, 2, "docs")]);
    assert!(
        selection(vec![project(3)], None)
            .resolve(&snapshot)
            .is_err()
    );
    assert!(
        selection(vec![project(1)], Some(vec![index(2)]))
            .resolve(&snapshot)
            .is_err()
    );
    Ok(())
}

#[test]
fn shared_index_is_executed_once_with_precise_selected_membership_attribution() -> Result<()> {
    let snapshot = frozen(vec![
        member(1, 1, "shared/api"),
        member(2, 1, "shared/impl"),
        member(3, 1, ""),
    ]);
    let resolved = selection(vec![project(2), project(1)], None).resolve(&snapshot)?;
    resolved.validate()?;
    assert_eq!(resolved.members.len(), 1);
    let shared = &resolved.members[0];
    assert_eq!(shared.project_ids(), vec![project(1), project(2)]);
    assert_eq!(shared.scope.len(), 2);
    assert_eq!(
        shared.projects_for(root(1), "shared/api/one.rs")?,
        vec![project(1)]
    );
    assert_eq!(
        shared.projects_for(root(1), "shared/impl/two.rs")?,
        vec![project(2)]
    );
    assert!(
        shared
            .projects_for(root(1), "shared/private.rs")?
            .is_empty()
    );
    assert!(
        shared
            .projects_for(root(1), "shared/api-other.rs")?
            .is_empty()
    );
    assert!(
        shared
            .projects_for(root(2), "shared/api/one.rs")?
            .is_empty()
    );
    assert!(
        shared
            .projects_for(root(1), "shared/api/../private.rs")
            .is_err()
    );
    Ok(())
}

#[test]
fn open_roster_preserves_nested_set_attribution_and_direct_member_scope() -> Result<()> {
    let agent = crate::scoped_reads::ScopeSelectionObservation {
        owner: crate::scoped_reads::SelectionOwnerKind::Agent,
        ..window()
    };
    let rows = [
        member(3, 1, "src/api/v1"),
        member(1, 1, "src/api"),
        member(2, 1, "docs"),
        member(1, 2, "public"),
    ];
    let named = selection(
        vec![project(3), project(1), project(2)],
        Some(vec![index(2), index(1)]),
    );
    let all = named.resolve_open_members(&[], &rows, agent)?;
    assert_eq!(all.project_ids, [project(1), project(2), project(3)]);
    let a = &all.members[0];
    assert_eq!(a.index_id, index(1));
    assert_eq!(
        a.scope,
        vec![
            atom("docs", PathScope::Subtree),
            atom("src/api", PathScope::Subtree)
        ]
    );
    assert_eq!(
        a.projects_for(root(1), "src/api/v1/file.rs")?,
        [project(1), project(3)]
    );
    assert_eq!(a.projects_for(root(1), "docs/a.md")?, [project(2)]);
    assert!(a.projects_for(root(1), "private/x")?.is_empty());
    let b = &all.members[1];
    assert_eq!((b.index_id, b.project_ids()), (index(2), vec![project(1)]));
    assert_eq!(b.scope, vec![atom("public", PathScope::Subtree)]);

    let direct = [(index(1), vec![root(1)])];
    let mixed = named.resolve_open_members(&direct, &rows[3..], agent)?;
    assert_eq!(mixed.project_ids, [project(1)]);
    assert_eq!(mixed.members[0].scope, [atom("", PathScope::Subtree)]);
    assert!(mixed.members[0].memberships.is_empty());
    assert_eq!(&mixed.members[1], b);
    let one = selection(vec![project(1)], Some(vec![index(2)]));
    assert_eq!(
        one.resolve_open_members(&[], &rows[3..], agent)?.members,
        std::slice::from_ref(b)
    );
    let bare = selection(vec![], Some(vec![index(1)]));
    assert_eq!(
        bare.resolve_open_members(&direct, &[], agent)?.members,
        [mixed.members[0].clone()]
    );
    assert!(
        named.resolve_open_members(&direct, &rows, agent).is_err(),
        "direct and restricted evidence for the same index"
    );
    assert!(
        named.resolve_open_members(&[], &rows[3..], agent).is_err(),
        "missing named index"
    );
    assert!(
        named
            .resolve_open_members(&direct, &rows[3..], window())
            .is_err(),
        "foreign owner"
    );
    Ok(())
}

#[test]
fn explicit_subset_does_not_import_project_defaults_or_unselected_members() -> Result<()> {
    let snapshot = frozen(vec![
        member(1, 1, "one"),
        member(1, 2, "two"),
        member(2, 1, "private"),
    ]);
    let all = selection(vec![project(1)], None).resolve(&snapshot)?;
    assert_eq!(
        all.members.iter().map(|m| m.index_id).collect::<Vec<_>>(),
        vec![index(1), index(2)]
    );
    let subset = selection(vec![project(1)], Some(vec![index(2)])).resolve(&snapshot)?;
    assert_eq!(subset.members.len(), 1);
    assert_eq!(subset.members[0].index_id, index(2));
    assert_ne!(all.identity()?, subset.identity()?);
    Ok(())
}

#[test]
fn public_selection_observation_binds_full_authority_without_repeating_scope_predicates()
-> Result<()> {
    let mut resolved = selection(vec![project(1)], None)
        .resolve(&frozen(vec![member(1, 1, "one"), member(1, 2, "two")]))?;
    let observation = resolved.observation()?;
    assert_eq!(observation.project_ids, vec![project(1)]);
    assert_eq!(observation.index_ids, vec![index(1), index(2)]);
    assert_eq!(observation.identity, resolved.identity()?);
    let encoded = serde_json::to_value(&observation)?;
    assert_eq!(encoded.as_object().unwrap().len(), 5);
    assert!(encoded.get("members").is_none());
    assert!(!encoded.to_string().contains("source_root_id"));
    resolved.members[0].memberships[0].membership.revision = CatalogRevision::INITIAL.next()?;
    assert_ne!(observation.identity, resolved.observation()?.identity);
    let before = resolved.observation()?;
    resolved.members[0].memberships[0].source_revision = CatalogRevision::INITIAL.next()?;
    assert_ne!(before.identity, resolved.observation()?.identity);
    Ok(())
}

#[test]
fn canonical_union_preserves_exact_component_and_root_boundaries() -> Result<()> {
    let mut other_root = atom("src", PathScope::Exact);
    other_root.source_root_id = root(2);
    let union = canonical_scope_union([
        atom("src/one", PathScope::Exact),
        atom("src", PathScope::Subtree),
        atom("src-other", PathScope::Exact),
        atom("src", PathScope::Subtree),
        other_root.clone(),
    ])?;
    assert_eq!(union.len(), 3);
    assert!(union.contains(&other_root));
    assert!(union.contains(&atom("src-other", PathScope::Exact)));
    let exact = canonical_scope_union([
        atom("file", PathScope::Exact),
        atom("file/child", PathScope::Exact),
    ])?;
    assert_eq!(exact.len(), 2);
    assert!(canonical_scope_union([atom("", PathScope::Exact)]).is_err());
    assert!(canonical_scope_union((0..4097).map(|_| atom("src", PathScope::Subtree))).is_err());
    Ok(())
}

#[test]
fn generated_utf8_unions_match_exactly_the_input_positive_predicate() -> Result<()> {
    // Fixed-seed, bounded original scopes. The predicate, not the implementation
    // representation, establishes no scope broadening or dropped permissions.
    let mut seed = 0x1a1c_7007_u64;
    for _ in 0..64 {
        let mut input = Vec::new();
        for _ in 0..16 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let root_id = root(((seed >> 8) % 3) as u8);
            let n = seed % 8;
            input.push(ScopeAtom {
                source_root_id: root_id,
                kind: if seed & 1 == 0 {
                    PathScope::Exact
                } else {
                    PathScope::Subtree
                },
                path: format!("café/δ{n}"),
            });
        }
        let union = canonical_scope_union(input.clone())?;
        for r in 0..3 {
            for n in 0..10 {
                for suffix in ["", "/child", "-other"] {
                    let path = format!("café/δ{n}{suffix}");
                    assert_eq!(
                        input.iter().any(|a| a.matches_canonical(root(r), &path)),
                        union.iter().any(|a| a.matches_canonical(root(r), &path))
                    );
                }
            }
        }
        assert_eq!(union, canonical_scope_union(union.clone())?);
        let mut reversed = input;
        reversed.reverse();
        assert_eq!(union, canonical_scope_union(reversed)?);
    }
    Ok(())
}

#[test]
fn all_shared_allocations_sum_to_one_total_in_canonical_index_order() -> Result<()> {
    for count in 1..=32_u8 {
        let snapshot = frozen((1..=count).rev().map(|n| member(1, n, "src")).collect());
        let resolved = selection(vec![project(1)], None).resolve(&snapshot)?;
        for limit in [1, 2, 31, 32, 33, 100] {
            let budgets = SharedBudgets {
                limit,
                max_bytes: 101,
                deadline_ms: 97,
                verification_max_sources: 8,
                verification_max_bytes: 103,
                verification_deadline_ms: 89,
                limit_per_index: None,
            };
            let allocated = budgets.allocate(&resolved)?;
            assert_eq!(allocated.iter().map(|a| a.limit).sum::<usize>(), limit);
            assert_eq!(allocated.iter().map(|a| a.max_bytes).sum::<usize>(), 101);
            assert_eq!(allocated.iter().map(|a| a.deadline_ms).sum::<u64>(), 97);
            assert_eq!(
                allocated
                    .iter()
                    .map(|a| a.verification_max_sources)
                    .sum::<usize>(),
                8
            );
            assert_eq!(
                allocated
                    .iter()
                    .map(|a| a.verification_max_bytes)
                    .sum::<u64>(),
                103
            );
            assert_eq!(
                allocated
                    .iter()
                    .map(|a| a.verification_deadline_ms)
                    .sum::<u64>(),
                89
            );
            assert!(
                allocated
                    .windows(2)
                    .all(|p| p[0].index_id < p[1].index_id && p[0].limit >= p[1].limit)
            );
        }
    }
    Ok(())
}

#[test]
fn execution_time_is_reserved_for_count_and_byte_eligible_members() -> Result<()> {
    for (members, limit, bytes, per_index, time, expected) in [
        (1, 1, 1, None, 5, vec![5]),
        (2, 2, 2, None, 5, vec![3, 2]),
        (4, 2, 4, None, 9, vec![5, 4, 0, 0]),
        (4, 8, 2, Some(2), 9, vec![5, 4, 0, 0]),
        (4, 4, 4, None, 2, vec![1, 1, 0, 0]),
        (32, 1, 32, None, 5000, [&[5000][..], &[0; 31]].concat()),
    ] {
        let snapshot = frozen((1..=members).rev().map(|n| member(1, n, "src")).collect());
        let resolved = selection(vec![project(1)], None).resolve(&snapshot)?;
        let budgets = SharedBudgets {
            limit,
            max_bytes: bytes,
            limit_per_index: per_index,
            deadline_ms: time,
            verification_max_sources: 8,
            verification_max_bytes: 1024,
            verification_deadline_ms: 97,
        };
        let allocations = budgets.allocate(&resolved)?;
        assert_eq!(
            allocations
                .iter()
                .map(|a| a.deadline_ms)
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            allocations.iter().filter(|a| a.admits_read()).count(),
            expected.iter().filter(|&&ms| ms > 0).count()
        );
        assert!(
            SharedBudgets {
                limit: 0,
                ..budgets
            }
            .allocate(&resolved)
            .is_err()
        );
        assert!(
            SharedBudgets {
                max_bytes: 0,
                ..budgets
            }
            .allocate(&resolved)
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn publication_vectors_compare_only_the_same_authority_and_selected_set() {
    use PublicationRelation::*;
    assert_eq!(vector([1, 2]).compare(&vector([1, 2])), Equal);
    assert_eq!(vector([1, 2]).compare(&vector([2, 3])), Older);
    assert_eq!(vector([3, 4]).compare(&vector([2, 3])), Newer);
    assert_eq!(vector([1, 4]).compare(&vector([2, 3])), Incomparable);
    let mut foreign = vector([1, 2]);
    foreign.authority = Sha256Digest::from_bytes([8; 32]);
    assert_eq!(foreign.compare(&vector([1, 2])), Incomparable);
    let mut subset = vector([1, 2]);
    subset.members.pop();
    assert_eq!(subset.compare(&vector([1, 2])), Incomparable);
    let mut missing = vector([1, 2]);
    missing.members[0].publication = None;
    assert_eq!(missing.compare(&vector([1, 2])), Unknown);
    let mut fork = vector([1, 2]);
    fork.members[0].publication = Some(envelope(1, 99));
    assert_eq!(fork.compare(&vector([1, 2])), Inconsistent);
    let mut corrupt = vector([1, 2]);
    corrupt.members[0].publication.as_mut().unwrap().generation = 99;
    assert_eq!(corrupt.compare(&vector([1, 2])), Unknown);
    let mut incarnation = vector([1, 2]);
    let p = incarnation.members[0].publication.as_mut().unwrap();
    p.incarnation = Incarnation::from_bytes([7; 16]);
    p.token.incarnation = p.incarnation;
    assert_eq!(incarnation.compare(&vector([1, 2])), Incomparable);
}

#[test]
fn legacy_null_and_failed_positive_observations_cannot_confirm_a_publication() -> Result<()> {
    let index_id = index(1);
    let observed = envelope(1, 2);
    let decode = |value| serde_json::from_value::<MemberPublication>(value);
    let legacy = decode(json!({"index_id":index_id, "publication":null}))?;
    assert_eq!(legacy, MemberPublication::unobserved(index_id, None));
    let positive = decode(json!({"index_id":index_id, "publication":observed}))?;
    assert_eq!(positive.current(), Some(&observed));
    let failed =
        decode(json!({"index_id":index_id, "state":"unobserved", "publication":observed}))?;
    assert_eq!(failed.publication.as_ref(), Some(&observed));
    assert_eq!(failed.current(), None);
    assert!(decode(json!({"index_id":index_id, "state":"published"})).is_err());
    assert!(
        decode(json!({"index_id":index_id, "state":"unpublished", "publication":observed}))
            .is_err()
    );
    assert!(decode(json!({"index_id":index_id, "state":null, "publication":observed})).is_err());
    Ok(())
}

#[test]
fn cursor_identity_binds_publications_scope_controls_positions_but_not_observation_dates()
-> Result<()> {
    let resolved = selection(vec![project(1)], None)
        .resolve(&frozen(vec![member(1, 1, "one"), member(1, 2, "two")]))?;
    let base = vector([1, 2]);
    let controls = json!({"mode":"lexical","limit":8,"reply_detail":"lean"});
    let positions = BTreeMap::from([(index(1), 3), (index(2), 4)]);
    let identity = continuation_identity(&base, &resolved, &controls, &positions)?;
    #[derive(serde::Serialize)]
    struct LegacyMember<'a> {
        index_id: IndexId,
        publication: &'a Option<RevisionEnvelope>,
    }
    let legacy_members: Vec<_> = base
        .members
        .iter()
        .map(|m| LegacyMember {
            index_id: m.index_id,
            publication: &m.publication,
        })
        .collect();
    let legacy_identity = framed_digest(
        b"airk/combined-continuation/1",
        &[
            &serde_json::to_vec(&(base.authority, legacy_members))?,
            &serde_json::to_vec(&resolved)?,
            &serde_json::to_vec(&controls)?,
            &serde_json::to_vec(&positions)?,
        ],
    );
    assert_eq!(identity, legacy_identity);
    for absent in [
        MemberPublication::unobserved(index(1), base.members[0].publication.clone()),
        MemberPublication::unobserved(index(1), None),
        MemberPublication::observed(index(1), None),
    ] {
        let mut unconfirmed = base.clone();
        unconfirmed.members[0] = absent;
        assert!(continuation_identity(&unconfirmed, &resolved, &controls, &positions).is_err());
    }
    let mut dated = base.clone();
    dated.observed_from_unix_ms = 100;
    dated.observed_to_unix_ms = 200;
    assert_eq!(
        identity,
        continuation_identity(&dated, &resolved, &controls, &positions)?
    );
    assert_ne!(
        identity,
        continuation_identity(&vector([1, 3]), &resolved, &controls, &positions)?
    );
    assert_ne!(
        identity,
        continuation_identity(&base, &resolved, &json!({"mode":"vector"}), &positions)?
    );
    assert_ne!(
        identity,
        continuation_identity(
            &base,
            &resolved,
            &controls,
            &BTreeMap::from([(index(1), 4), (index(2), 4)])
        )?
    );
    let mut narrowed = resolved.clone();
    narrowed.members[0].memberships[0].membership.scope[0].path = "one/private".into();
    narrowed.members[0].scope = narrowed.members[0].memberships[0].membership.scope.clone();
    assert_ne!(
        identity,
        continuation_identity(&base, &narrowed, &controls, &positions)?
    );
    let mut subset = base;
    subset.members.pop();
    assert!(continuation_identity(&subset, &resolved, &controls, &positions).is_err());
    assert_eq!(rank_contribution(0), 1.0 / 61.0);
    assert_eq!(rank_contribution(1), 1.0 / 62.0);
    Ok(())
}

#[test]
fn selection_resolution_keeps_the_membership_rules_and_names_its_source() -> Result<()> {
    use crate::scoped_reads::{ScopeSelectionObservation, SelectionOwnerKind};
    let memberships = vec![
        member(1, 1, "app"),
        member(2, 1, "shared"),
        member(1, 2, "docs"),
    ];
    let query = selection(vec![project(1), project(2)], None);
    let source = ScopeSelectionObservation {
        owner: SelectionOwnerKind::Window,
        scope_identity: Sha256Digest::from_bytes([0x0c; 32]),
        catalog_revision: CatalogRevision::try_from(5_u64)?,
    };
    let selected = query.resolve_selection(&memberships, source)?;
    assert_eq!(selected.project_ids, vec![project(1), project(2)]);
    assert_eq!(selected.selection, source);
    let mut admin = query.resolve_selection(
        &memberships,
        ScopeSelectionObservation {
            owner: SelectionOwnerKind::Admin,
            ..source
        },
    )?;
    assert_eq!(admin.members, selected.members);
    assert_ne!(admin.identity()?, selected.identity()?);
    let observed = serde_json::to_value(selected.observation()?)?;
    assert!(observed.get("grant_id").is_none() && observed.get("grant_revision").is_none());
    assert_eq!(
        observed["selection"],
        json!({"owner":"window","scope_identity":"0c".repeat(32),"catalog_revision":5})
    );
    // The resolver refuses an unknown project and an index outside the
    // project union.
    assert!(
        selection(vec![project(3)], None)
            .resolve_selection(&memberships, source)
            .is_err()
    );
    assert!(
        selection(vec![project(2)], Some(vec![index(2)]))
            .resolve_selection(&memberships, source)
            .is_err()
    );
    // A removed catalog-grant field never decodes.
    let mut encoded = serde_json::to_value(&selected)?;
    encoded["grant_id"] = json!(format!("grt_{}", "01".repeat(16)));
    assert!(serde_json::from_value::<ResolvedSelection>(encoded).is_err());
    // An agent selection may carry membership-backed members and their
    // Projects (open set membership, 6f59f78d9). Its identity stays its own,
    // and a membership still needs its Project in the selection.
    admin.selection.owner = SelectionOwnerKind::Agent;
    admin.validate()?;
    assert_ne!(admin.identity()?, selected.identity()?);
    admin.project_ids.pop();
    assert!(
        admin.validate().is_err(),
        "an agent membership outside the selected Projects is foreign"
    );
    admin.project_ids.clear();
    assert!(
        admin.validate().is_err(),
        "an agent selection without Projects keeps no memberships"
    );
    Ok(())
}

fn agent_observation() -> crate::scoped_reads::ScopeSelectionObservation {
    crate::scoped_reads::ScopeSelectionObservation {
        owner: crate::scoped_reads::SelectionOwnerKind::Agent,
        scope_identity: Sha256Digest::from_bytes([0x0a; 32]),
        catalog_revision: CatalogRevision::INITIAL,
    }
}

/// U106(d): an open read resolves its named indexes whole, with no Project,
/// and shares the combined budget split across its members.
#[test]
fn open_resolution_reads_named_indexes_whole_and_shares_budgets() -> Result<()> {
    let query = selection(Vec::new(), Some(vec![index(2), index(1)]));
    assert!(
        query.validate().is_err(),
        "an open read never passes the Project rule"
    );
    query.validate_open()?;
    let members = vec![
        (index(2), vec![root(5), root(4)]),
        (index(1), vec![root(3)]),
    ];
    let resolved = query.resolve_open(&members, agent_observation())?;
    assert!(resolved.project_ids.is_empty());
    assert_eq!(
        resolved
            .members
            .iter()
            .map(|member| member.index_id)
            .collect::<Vec<_>>(),
        vec![index(1), index(2)]
    );
    for member in &resolved.members {
        assert!(member.memberships.is_empty());
        assert!(member.project_ids().is_empty());
        assert!(
            member
                .scope
                .iter()
                .all(|atom| atom.kind == PathScope::Subtree && atom.path.is_empty())
        );
    }
    assert_eq!(resolved.member(index(2)).unwrap().scope.len(), 2);
    let budgets = SharedBudgets {
        limit: 11,
        max_bytes: 4096,
        deadline_ms: 1000,
        verification_max_sources: 0,
        verification_max_bytes: 0,
        verification_deadline_ms: 0,
        limit_per_index: None,
    };
    let allocations = budgets.allocate(&resolved)?;
    assert_eq!(allocations.len(), 2);
    assert_eq!(allocations.iter().map(|a| a.limit).sum::<usize>(), 11);
    let observation = serde_json::to_value(resolved.observation()?)?;
    assert_eq!(observation["project_ids"], json!([]));
    assert_eq!(observation["selection"]["owner"], "agent");
    // Its identity is never a window selection's over the same members.
    let mut window = resolved.clone();
    window.selection = crate::scoped_reads::ScopeSelectionObservation {
        owner: crate::scoped_reads::SelectionOwnerKind::Window,
        ..agent_observation()
    };
    assert!(
        window.validate().is_err(),
        "a window selection needs a Project"
    );
    Ok(())
}

#[test]
fn open_resolution_refuses_projects_owners_and_member_mismatches() -> Result<()> {
    let query = selection(Vec::new(), Some(vec![index(1)]));
    let whole = vec![(index(1), vec![root(3)])];
    // A Project or no named index is not an open read.
    assert!(
        selection(vec![project(1)], Some(vec![index(1)]))
            .resolve_open(&whole, agent_observation())
            .is_err()
    );
    assert!(selection(Vec::new(), None).validate_open().is_err());
    // Only an agent selection.
    let window = crate::scoped_reads::ScopeSelectionObservation {
        owner: crate::scoped_reads::SelectionOwnerKind::Window,
        ..agent_observation()
    };
    assert!(query.resolve_open(&whole, window).is_err());
    // Members equal the named indexes exactly and read at least one source.
    for members in [
        vec![],
        vec![(index(2), vec![root(3)])],
        vec![(index(1), vec![root(3)]), (index(2), vec![root(4)])],
        vec![(index(1), vec![root(3)]), (index(1), vec![root(4)])],
        vec![(index(1), vec![])],
    ] {
        assert!(query.resolve_open(&members, agent_observation()).is_err());
    }
    // A narrowed atom or a project membership is not a whole open member.
    let mut resolved = query.resolve_open(&whole, agent_observation())?;
    resolved.members[0].scope[0].path = "src".into();
    assert!(resolved.validate().is_err());
    let mut resolved = query.resolve_open(&whole, agent_observation())?;
    resolved.members[0].memberships.push(member(1, 1, ""));
    assert!(resolved.validate().is_err());
    // An agent selection may name Projects for its membership-backed members
    // (open set membership, 6f59f78d9). A direct member still reads whole and
    // only an agent selection admits a member without a membership.
    let mut resolved = query.resolve_open(&whole, agent_observation())?;
    resolved.project_ids.push(project(1));
    resolved.validate()?;
    resolved.members[0].scope[0].path = "src".into();
    assert!(resolved.validate().is_err());
    for (granting, valid) in [(1, true), (2, false)] {
        let mut resolved = query.resolve_open(&whole, agent_observation())?;
        resolved.project_ids.push(project(1));
        resolved.members[0]
            .memberships
            .push(member(granting, 1, ""));
        resolved.members[0].scope = resolved.members[0].memberships[0].membership.scope.clone();
        assert_eq!(
            resolved.validate().is_ok(),
            valid,
            "membership from {granting}"
        );
    }
    let mut resolved = query.resolve_open(&whole, agent_observation())?;
    resolved.project_ids.push(project(1));
    resolved.selection.owner = crate::scoped_reads::SelectionOwnerKind::Window;
    assert!(
        resolved.validate().is_err(),
        "a window member needs a membership"
    );
    Ok(())
}

/// U107 contract: `limit_per_index` is absent from the pre-U107 encoding,
/// the last field when present, bounded to 1..100 and never `null`
/// (`fixtures/wire/combined_budgets.json`).
#[test]
fn shared_budget_encodings_match_the_reviewed_fixture() -> Result<()> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/wire/combined_budgets.json"
    ))?;
    for case in fixture["encodings"].as_array().unwrap() {
        let budgets: SharedBudgets = serde_json::from_value(case["budgets"].clone())?;
        budgets.validate()?;
        let bytes = case["bytes"].as_str().unwrap();
        assert_eq!(serde_json::to_string(&budgets)?, bytes, "{}", case["name"]);
        assert_eq!(serde_json::from_str::<SharedBudgets>(bytes)?, budgets);
    }
    for case in fixture["invalid_budgets"].as_array().unwrap() {
        let budgets: SharedBudgets = serde_json::from_value(case["budgets"].clone())?;
        assert!(budgets.validate().is_err(), "{}", case["name"]);
    }
    for case in fixture["rejected_encodings"].as_array().unwrap() {
        assert!(
            serde_json::from_str::<SharedBudgets>(case["bytes"].as_str().unwrap()).is_err(),
            "{}",
            case["name"]
        );
    }
    assert_eq!(
        LIMIT_PER_INDEX_TOO_LARGE,
        "combined_limit_per_index_too_large"
    );
    Ok(())
}

/// U107 behaviour: the reviewed allocation cases of
/// `fixtures/wire/combined_budgets.json`, through `per_index_cap` and
/// `SharedBudgets::allocate`.
#[test]
fn per_index_allocations_match_the_reviewed_fixture() -> Result<()> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/wire/combined_budgets.json"
    ))?;
    for case in fixture["allocations"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let members = case["members"].as_u64().unwrap() as usize;
        let limit = case["limit"].as_u64().map(|limit| limit as usize);
        let per_index = case["limit_per_index"].as_u64().map(|value| value as usize);
        let indexes: Vec<_> = (1..=members as u8).map(index).collect();
        let selection = QuerySelection {
            project_ids: Vec::new(),
            index_ids: Some(indexes.clone()),
            member_availability: MemberAvailability::Report,
        }
        .resolve_open(
            &indexes
                .iter()
                .map(|id| (*id, vec![root(1)]))
                .collect::<Vec<_>>(),
            agent_observation(),
        )?;
        let overall = match per_index {
            Some(per_index) => match per_index_cap(members, limit, per_index) {
                Ok(cap) => cap,
                Err(error) => {
                    assert!(error.is::<LimitPerIndexTooLarge>(), "{name}: {error}");
                    assert_eq!(case["refused"], LIMIT_PER_INDEX_TOO_LARGE, "{name}");
                    continue;
                }
            },
            None => limit.unwrap(),
        };
        assert!(case.get("refused").is_none(), "{name} was not refused");
        if let Some(expected) = case.get("expected_overall_limit") {
            assert_eq!(overall as u64, expected.as_u64().unwrap(), "{name}");
        }
        let budgets = SharedBudgets {
            limit: overall,
            max_bytes: case["max_bytes"].as_u64().unwrap() as usize,
            deadline_ms: 2000,
            verification_max_sources: 0,
            verification_max_bytes: 0,
            verification_deadline_ms: 0,
            limit_per_index: per_index,
        };
        let allocations = budgets.allocate(&selection)?;
        let limits: Vec<u64> = allocations.iter().map(|a| a.limit as u64).collect();
        match case.get("expected_limits") {
            Some(expected) => assert_eq!(serde_json::to_value(&limits)?, *expected, "{name}"),
            None => assert!(
                limits
                    .iter()
                    .all(|limit| Some(*limit) == case["expected_limits_each"].as_u64()),
                "{name}"
            ),
        }
        if let Some(expected) = case.get("expected_max_bytes") {
            let bytes: Vec<u64> = allocations.iter().map(|a| a.max_bytes as u64).collect();
            assert_eq!(serde_json::to_value(&bytes)?, *expected, "{name}");
        }
    }
    // A per-index request whose total exceeds the carried cap is refused by
    // `allocate` itself, not only by the cap helper.
    let selection = QuerySelection {
        project_ids: Vec::new(),
        index_ids: Some(vec![index(1), index(2)]),
        member_availability: MemberAvailability::Report,
    }
    .resolve_open(
        &[(index(1), vec![root(1)]), (index(2), vec![root(1)])],
        agent_observation(),
    )?;
    let over = SharedBudgets {
        limit: 9,
        max_bytes: 8192,
        deadline_ms: 2000,
        verification_max_sources: 0,
        verification_max_bytes: 0,
        verification_deadline_ms: 0,
        limit_per_index: Some(5),
    };
    assert!(
        over.allocate(&selection)
            .unwrap_err()
            .is::<LimitPerIndexTooLarge>()
    );
    Ok(())
}

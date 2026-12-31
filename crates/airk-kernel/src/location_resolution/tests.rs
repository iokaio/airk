// SPDX-License-Identifier: Apache-2.0
//! The resolver over a hand-built listing. Every expectation is written out;
//! none is derived from the code under test.
use super::*;
use airk_core::{
    agent_availability::FolderPolicy,
    catalog_management::CatalogSource,
    evidence_read::{EvidenceMemberPage, FolderRefresh},
    group_rules::{GroupMember, GroupRule, GroupSummary, RootWitness, RuleId, RuleMode},
    identity::{Incarnation, RevisionToken, Sha256Digest},
    index_catalog::{
        CatalogRevision, PolicyReference, QueryProject, SourceImportState, SourceRootId,
    },
    index_freshness::{FolderFreshness, FreshnessCoverage},
    location_selection::LocationInclude,
    service::ProjectRegistration,
};

const PAYMENTS: IndexId = IndexId::from_identity(Incarnation::from_bytes([1; 16]));
const EXPORTER: IndexId = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
const PAYMENTS_ROOT: SourceRootId = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
const EXPORTER_ROOT: SourceRootId = SourceRootId::from_identity(Incarnation::from_bytes([4; 16]));
const SHARED_ROOT: SourceRootId = SourceRootId::from_identity(Incarnation::from_bytes([5; 16]));
const TEAM: QueryProjectId = QueryProjectId::from_identity(Incarnation::from_bytes([6; 16]));
const PAYMENTS_GROUP: QueryProjectId =
    QueryProjectId::from_identity(Incarnation::from_bytes([7; 16]));

fn at(index_id: IndexId, source_root_id: SourceRootId, path: &str) -> Location {
    Location {
        index_id,
        source_root_id,
        path: path.into(),
    }
}

fn rule(group: QueryProjectId, at: Location, mode: RuleMode) -> GroupRule {
    GroupRule {
        id: RuleId::group(group, &at, mode),
        at,
        mode,
        reviewed_root: RootWitness(Sha256Digest::from_bytes([0; 32])),
        review: None,
    }
}

/// What the workers of a test answer: which places they publish.
type Publishes<'a> = &'a dyn Fn(&Location) -> bool;

/// Every step of one resolution, each proof answered as `publishes` says. A
/// folder's typed locations are proved the same way, and every answer comes
/// from one publication per folder.
fn proved(
    selection: ReadSelection<'_>,
    publishes: Publishes<'_>,
) -> (Resolved<Resolution>, Vec<MemberProof>) {
    let mut proofs = Proofs::default();
    let mut asked = Vec::new();
    for _ in 0..4 {
        match selection.step(&proofs) {
            Ok(Step::Done(resolution)) => return (Ok(*resolution), asked),
            Err(refused) => return (Err(refused), asked),
            Ok(Step::Prove { proofs: wanted, .. }) => {
                for proof in wanted {
                    let reply = answer(&proof, publishes);
                    asked.push(proof.clone());
                    if let Err(refused) = proofs.record(&proof, reply) {
                        return (Err(refused), asked);
                    }
                }
            }
        }
    }
    panic!("the resolution does not settle");
}

fn revision_of(index_id: IndexId) -> RevisionToken {
    let folder = if index_id == PAYMENTS { "01" } else { "02" };
    format!("airk-r1:{}:4:{}", folder.repeat(16), "05".repeat(32))
        .parse()
        .unwrap()
}

fn answer(proof: &MemberProof, publishes: Publishes<'_>) -> Option<EvidenceMemberReply> {
    let member = &proof.member;
    let evaluated = revision_of(member.index_id);
    let typed = member.included.iter().chain(&member.excluded);
    if !typed.into_iter().all(publishes) {
        return Some(EvidenceMemberReply::Refused {
            code: EvidenceRefused::LocationNotFound,
            evaluated,
            total_lines: None,
        });
    }
    let MemberOperation::Locate { at, .. } = &member.operation else {
        panic!("a proof only locates");
    };
    Some(EvidenceMemberReply::Page(Box::new(EvidenceMemberPage {
        revision: evaluated,
        freshness: FolderFreshness::unavailable(
            Some(member.index_id),
            FreshnessCoverage::Folder,
            0,
        ),
        gaps: Vec::new(),
        output: MemberOutput::Located(at.iter().map(publishes).collect()),
    })))
}

/// A selection over folders that publish every typed place.
fn resolve(
    listing: &CatalogListing,
    base: &BaseChoice,
    audience: ReadAudience,
    availability: Option<&AvailabilitySnapshot>,
    request: &LocationRequest,
) -> Resolved<Resolution> {
    resolve_within(
        listing,
        base,
        Within::default(),
        audience,
        availability,
        request,
    )
}

fn resolve_within(
    listing: &CatalogListing,
    base: &BaseChoice,
    within: Within<'_>,
    audience: ReadAudience,
    availability: Option<&AvailabilitySnapshot>,
    request: &LocationRequest,
) -> Resolved<Resolution> {
    proved(
        ReadSelection {
            listing,
            base,
            within,
            audience,
            availability,
            request,
            target: Target::Selection,
        },
        &|_| true,
    )
    .0
}

/// Payments: its own root and `@shared`. Exporter: one root. Team takes
/// `src` of Payments without `src/vendor`, and all of Exporter. A group also
/// named Payments makes the bare name ambiguous.
fn listing() -> CatalogListing {
    let revision = CatalogRevision::INITIAL;
    let folder = |id, name: &str| IndexDefinition {
        id,
        name: name.into(),
        backing: ProjectRegistration::new(
            format!("/w/{name}"),
            format!("/w/{name}-data"),
            name.into(),
        )
        .unwrap(),
        definition_revision: revision,
        source_revision: revision,
        policy: None,
        tombstone: false,
        source_import: SourceImportState::Complete,
        description: None,
        index_data: None,
    };
    let source = |id, index_id, path: &str, aliases: &[&str]| CatalogSource {
        id,
        index_id,
        canonical_path: path.into(),
        owner: aliases.is_empty(),
        enabled: true,
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
    };
    let team = vec![
        rule(TEAM, at(PAYMENTS, PAYMENTS_ROOT, "src"), RuleMode::Subtree),
        rule(
            TEAM,
            at(PAYMENTS, PAYMENTS_ROOT, "src/vendor"),
            RuleMode::Exclude,
        ),
        rule(TEAM, at(EXPORTER, EXPORTER_ROOT, ""), RuleMode::Subtree),
    ];
    let group = |id, name: &str, rules: &[GroupRule]| QueryProject {
        id,
        name: name.into(),
        definition_revision: revision,
        scope_revision: revision,
        defaults_revision: revision,
        default_indexes: Vec::new(),
        description: None,
        group: GroupSummary::of(rules),
    };
    let member = |index_id, rules: &[GroupRule]| GroupMember {
        project_id: TEAM,
        index_id,
        revision,
        rules: rules.to_vec(),
    };
    CatalogListing {
        namespace: Incarnation::from_bytes([8; 16]),
        revision: Some(revision),
        indexes: vec![folder(PAYMENTS, "Payments"), folder(EXPORTER, "Exporter")],
        projects: vec![
            group(TEAM, "Team", &team),
            group(PAYMENTS_GROUP, "Payments", &[]),
        ],
        memberships: vec![member(PAYMENTS, &team[..2]), member(EXPORTER, &team[2..])],
        sources: vec![
            source(PAYMENTS_ROOT, PAYMENTS, "/w/payments", &[]),
            source(SHARED_ROOT, PAYMENTS, "/w/shared", &["shared"]),
            source(EXPORTER_ROOT, EXPORTER, "/w/exporter", &[]),
        ],
    }
}

fn team() -> BaseChoice {
    BaseChoice {
        folders: Vec::new(),
        groups: vec![TEAM],
    }
}

fn payments() -> BaseChoice {
    BaseChoice {
        folders: vec![PAYMENTS],
        groups: Vec::new(),
    }
}

fn include(folder: Option<&str>, path: &str, mode: LocationMode) -> LocationInclude {
    LocationInclude {
        mode,
        at: LocationSelector {
            folder: folder.map(Into::into),
            path: path.into(),
        },
    }
}

fn arm(at: Location) -> ReadArm {
    ReadArm {
        include: EffectiveArm {
            at,
            repository: None,
        },
    }
}

/// Payments is on with `src/secret` excluded; Exporter is off.
fn availability() -> AvailabilitySnapshot {
    AvailabilitySnapshot::project(
        41,
        &[
            FolderPolicy {
                index_id: PAYMENTS,
                roots: [PAYMENTS_ROOT, SHARED_ROOT].into(),
                available: true,
                exclusions: vec![at(PAYMENTS, PAYMENTS_ROOT, "src/secret")],
            },
            FolderPolicy {
                index_id: EXPORTER,
                roots: [EXPORTER_ROOT].into(),
                available: false,
                exclusions: Vec::new(),
            },
        ],
        &[],
        &BTreeSet::new(),
    )
}

fn code<T: std::fmt::Debug>(result: Resolved<T>) -> EvidenceRefused {
    result.unwrap_err().code
}

#[test]
fn names_resolve_to_one_folder_or_group_and_ambiguity_lists_candidates() {
    let listing = listing();
    assert_eq!(
        named_base(&listing, "Exporter").unwrap().folders,
        [EXPORTER]
    );
    assert_eq!(named_base(&listing, "Team").unwrap().groups, [TEAM]);
    assert_eq!(named_base(&listing, "folder:Payments").unwrap(), payments());
    assert_eq!(
        named_base(&listing, "group:Payments").unwrap().groups,
        [PAYMENTS_GROUP]
    );
    let ambiguous = named_base(&listing, "Payments").unwrap_err();
    assert_eq!(ambiguous.code, EvidenceRefused::ScopeNameAmbiguous);
    assert_eq!(
        ambiguous.details,
        Some(ErrorDetails::Candidates {
            names: vec![
                "folder:idx_01010101010101010101010101010101".into(),
                "group:prj_07070707070707070707070707070707".into(),
            ]
        })
    );
    assert_eq!(
        code(named_base(&listing, "Nowhere")),
        EvidenceRefused::ScopeNameUnknown
    );
}

/// The catalog stores a Windows folder with the verbatim prefix. A caller's
/// working folder has none.
#[test]
fn a_workspace_path_finds_a_folder_stored_with_the_verbatim_prefix() {
    let mut listing = listing();
    let mut store = |index_id, path: &str| {
        let mut sources = listing.sources.iter_mut();
        let source = sources.find(|source| source.index_id == index_id).unwrap();
        source.canonical_path = path.into();
    };
    store(EXPORTER, r"\\?\C:\work\exporter");
    store(PAYMENTS, r"\\?\UNC\server\share\payments");
    let covering = |listing: &CatalogListing, path| covering_base(listing, path).unwrap().folders;
    assert_eq!(covering(&listing, r"C:\work\exporter\src"), [EXPORTER]);
    assert_eq!(
        covering(&listing, r"\\server\share\payments\api"),
        [PAYMENTS]
    );
    assert_eq!(
        code(covering_base(&listing, r"C:\work\exporter2")),
        EvidenceRefused::ScopeRequired
    );
    // A folder around another one leaves the choice to the caller.
    let mut sources = listing.sources.iter_mut();
    let outer = sources.find(|source| source.index_id == PAYMENTS).unwrap();
    outer.canonical_path = r"\\?\C:\work".into();
    assert_eq!(
        code(covering_base(&listing, r"C:\work\exporter\src")),
        EvidenceRefused::ScopeNameAmbiguous
    );
}

#[test]
fn a_workspace_path_selects_the_one_covering_folder() {
    let listing = listing();
    assert_eq!(
        covering_base(&listing, "/w/exporter/src/lib.rs")
            .unwrap()
            .folders,
        [EXPORTER]
    );
    assert_eq!(
        covering_base(&listing, "/w/shared").unwrap().folders,
        [PAYMENTS]
    );
    assert_eq!(
        code(covering_base(&listing, "/elsewhere")),
        EvidenceRefused::ScopeRequired
    );
    assert_eq!(
        code(stored_base(&listing, &[], &[])),
        EvidenceRefused::ScopeRequired
    );
}

#[test]
fn an_owner_group_keeps_its_saved_exclusions_for_the_whole_member() {
    let listing = listing();
    let resolution = resolve(
        &listing,
        &team(),
        ReadAudience::Owner,
        None,
        &LocationRequest::default(),
    )
    .unwrap();
    assert_eq!(resolution.label, "group:Team");
    assert!(!resolution.restricted);
    assert_eq!(
        resolution.scope.base,
        ResolvedBase::Group {
            group_id: TEAM,
            revision: CatalogRevision::INITIAL,
        }
    );
    assert_eq!(resolution.scope.availability_revision, None);
    let payments = resolution.member(PAYMENTS).unwrap();
    let expected = MemberSelection {
        index_id: PAYMENTS,
        arms: vec![arm(at(PAYMENTS, PAYMENTS_ROOT, "src"))],
        exclude: vec![at(PAYMENTS, PAYMENTS_ROOT, "src/vendor")],
        withheld: Vec::new(),
    };
    assert_eq!(payments.member, expected);
    assert_eq!(payments.base, expected);
    assert_eq!(
        payments.shown.exclude,
        [at(PAYMENTS, PAYMENTS_ROOT, "src/vendor")]
    );
    assert!(
        payments.included.is_empty()
            && payments.excluded.is_empty()
            && payments.repositories.is_empty()
    );
    let exporter = resolution.member(EXPORTER).unwrap();
    assert_eq!(exporter.member.arms, [arm(at(EXPORTER, EXPORTER_ROOT, ""))]);
    assert!(exporter.whole_folder() && !payments.whole_folder());
    assert_eq!(resolution.members.len(), 2);
}

#[test]
fn requested_locations_narrow_inside_the_base_and_never_widen_it() {
    let listing = listing();
    let ask = |rows: Vec<LocationInclude>, exclude: Vec<LocationSelector>| LocationRequest {
        include: Some(rows),
        exclude,
    };
    // `src/api` exists in both folders' primary roots.
    assert_eq!(
        code(resolve(
            &listing,
            &team(),
            ReadAudience::Owner,
            None,
            &ask(
                vec![include(None, "src/api", LocationMode::Subtree)],
                vec![]
            ),
        )),
        EvidenceRefused::LocationFolderRequired
    );
    let narrowed = resolve(
        &listing,
        &team(),
        ReadAudience::Owner,
        None,
        &ask(
            vec![include(Some("Payments"), "src/api", LocationMode::Subtree)],
            vec![LocationSelector {
                folder: Some("Payments".into()),
                path: "src/api/old".into(),
            }],
        ),
    )
    .unwrap();
    assert_eq!(narrowed.members.len(), 1);
    let member = &narrowed.members[0];
    // The request narrows the arms; the base's exclusions still hold.
    assert_eq!(
        member.member,
        MemberSelection {
            index_id: PAYMENTS,
            arms: vec![arm(at(PAYMENTS, PAYMENTS_ROOT, "src/api"))],
            exclude: vec![
                at(PAYMENTS, PAYMENTS_ROOT, "src/api/old"),
                at(PAYMENTS, PAYMENTS_ROOT, "src/vendor"),
            ],
            withheld: Vec::new(),
        }
    );
    // The session keeps the base; the worker proves both against it.
    assert_eq!(
        member.base,
        MemberSelection {
            index_id: PAYMENTS,
            arms: vec![arm(at(PAYMENTS, PAYMENTS_ROOT, "src"))],
            exclude: vec![at(PAYMENTS, PAYMENTS_ROOT, "src/vendor")],
            withheld: Vec::new(),
        }
    );
    assert_eq!(member.included, [at(PAYMENTS, PAYMENTS_ROOT, "src/api")]);
    assert_eq!(
        member.excluded,
        [at(PAYMENTS, PAYMENTS_ROOT, "src/api/old")]
    );
    assert_eq!(
        member.effective.exclude,
        [at(PAYMENTS, PAYMENTS_ROOT, "src/api/old")]
    );
    assert_eq!(
        member.shown.exclude,
        [
            at(PAYMENTS, PAYMENTS_ROOT, "src/api/old"),
            at(PAYMENTS, PAYMENTS_ROOT, "src/vendor"),
        ]
    );
    // What the group leaves out, or what lies outside its arms, cannot be
    // held by the base, so it is not found.
    for path in ["src/vendor/lib", "docs"] {
        assert_eq!(
            code(resolve(
                &listing,
                &team(),
                ReadAudience::Owner,
                None,
                &ask(
                    vec![include(Some("Payments"), path, LocationMode::Subtree)],
                    vec![]
                ),
            )),
            EvidenceRefused::LocationNotFound,
            "{path}"
        );
    }
    // One unmatched include is refused even beside a valid one; it is never
    // dropped while the other narrows the read.
    for unknown in ["docs", "src/vendor/lib"] {
        assert_eq!(
            code(resolve(
                &listing,
                &team(),
                ReadAudience::Owner,
                None,
                &ask(
                    vec![
                        include(Some("Payments"), "src/api", LocationMode::Subtree),
                        include(Some("Payments"), unknown, LocationMode::Subtree),
                    ],
                    vec![]
                ),
            )),
            EvidenceRefused::LocationNotFound,
            "{unknown}"
        );
    }
}

#[test]
fn aliases_and_repository_arms_resolve_to_their_own_root() {
    let listing = listing();
    let resolution = resolve(
        &listing,
        &payments(),
        ReadAudience::Owner,
        None,
        &LocationRequest {
            include: Some(vec![
                include(None, "@shared/notes", LocationMode::Subtree),
                include(None, "src", LocationMode::Repository),
            ]),
            exclude: Vec::new(),
        },
    )
    .unwrap();
    let member = resolution.member(PAYMENTS).unwrap();
    let repository = at(PAYMENTS, PAYMENTS_ROOT, "src");
    assert_eq!(
        member.member.arms,
        [
            ReadArm {
                include: EffectiveArm {
                    at: repository.clone(),
                    repository: Some(repository.clone()),
                },
            },
            arm(at(PAYMENTS, SHARED_ROOT, "notes")),
        ]
    );
    assert_eq!(member.repositories, [repository]);
    assert_eq!(resolution.label, "folder:Payments");
}

#[test]
fn an_agent_never_sees_withheld_folders_or_denied_subtrees() {
    let listing = listing();
    let snapshot = availability();
    let resolution = resolve(
        &listing,
        &team(),
        ReadAudience::Agent,
        Some(&snapshot),
        &LocationRequest::default(),
    )
    .unwrap();
    assert!(resolution.restricted);
    assert_eq!(resolution.scope.availability_revision, Some(41));
    assert_eq!(resolution.members.len(), 1);
    let member = &resolution.members[0];
    assert_eq!(
        member.member,
        MemberSelection {
            index_id: PAYMENTS,
            arms: vec![arm(at(PAYMENTS, PAYMENTS_ROOT, "src"))],
            exclude: vec![at(PAYMENTS, PAYMENTS_ROOT, "src/vendor")],
            withheld: vec![at(PAYMENTS, PAYMENTS_ROOT, "src/secret")],
        }
    );
    // The agent is shown neither the group's nor the shared exclusions.
    assert!(member.shown.exclude.is_empty());
    assert!(member.effective.exclude.is_empty());
    // A location in a withheld folder is not found, as if it did not exist.
    assert_eq!(
        code(resolve(
            &listing,
            &team(),
            ReadAudience::Agent,
            Some(&snapshot),
            &LocationRequest {
                include: Some(vec![include(
                    Some("Exporter"),
                    "src",
                    LocationMode::Subtree
                )]),
                exclude: Vec::new(),
            },
        )),
        EvidenceRefused::ScopeNameUnknown
    );
    // Only withheld folders: the agent's read is unavailable, not empty.
    assert_eq!(
        code(resolve(
            &listing,
            &BaseChoice {
                folders: vec![EXPORTER],
                groups: Vec::new(),
            },
            ReadAudience::Agent,
            Some(&snapshot),
            &LocationRequest::default(),
        )),
        EvidenceRefused::ScopedReadUnavailable
    );
}

#[test]
fn the_audience_and_the_availability_snapshot_go_together() {
    let listing = listing();
    let snapshot = availability();
    assert_eq!(
        code(resolve(
            &listing,
            &team(),
            ReadAudience::Agent,
            None,
            &LocationRequest::default(),
        )),
        EvidenceRefused::ScopedReadUnavailable
    );
    assert_eq!(
        code(resolve(
            &listing,
            &team(),
            ReadAudience::Owner,
            Some(&snapshot),
            &LocationRequest::default(),
        )),
        EvidenceRefused::ScopedReadUnavailable
    );
}

#[test]
fn a_group_in_review_is_refused_with_its_rules() {
    let mut listing = listing();
    let review = airk_core::group_rules::RuleReviewReason::LocationMissing;
    listing.projects[0].group.review = vec![airk_core::group_rules::RuleReview {
        id: RuleId::group(TEAM, &at(PAYMENTS, PAYMENTS_ROOT, "src"), RuleMode::Subtree),
        review,
    }];
    let refused = resolve(
        &listing,
        &team(),
        ReadAudience::Owner,
        None,
        &LocationRequest::default(),
    )
    .unwrap_err();
    assert_eq!(refused.code, EvidenceRefused::GroupReviewRequired);
    assert!(matches!(
        refused.details,
        Some(ErrorDetails::Rules { ref rules }) if rules.len() == 1
    ));
}

/// B1: a bare path is placed among the members whose effective base can hold
/// it, not among every folder that spells it.
#[test]
fn a_bare_path_resolves_to_the_one_member_whose_base_can_hold_it() {
    let listing = listing();
    // Payments leaves `src/vendor` out, so only Exporter can hold it.
    let owner = resolve(
        &listing,
        &team(),
        ReadAudience::Owner,
        None,
        &LocationRequest {
            include: Some(vec![include(None, "src/vendor/x", LocationMode::Subtree)]),
            exclude: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(owner.members.len(), 1);
    assert_eq!(owner.members[0].index.id, EXPORTER);
    // Exporter is off for an agent, so `src/api` is Payments' alone.
    let snapshot = availability();
    let agent = resolve(
        &listing,
        &team(),
        ReadAudience::Agent,
        Some(&snapshot),
        &LocationRequest {
            include: Some(vec![include(None, "src/api", LocationMode::Subtree)]),
            exclude: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(agent.members.len(), 1);
    assert_eq!(agent.members[0].index.id, PAYMENTS);
    assert_eq!(
        agent.members[0].included,
        [at(PAYMENTS, PAYMENTS_ROOT, "src/api")]
    );
    // An ambiguous bare path names its candidates by folder ID.
    let refused = resolve(
        &listing,
        &team(),
        ReadAudience::Owner,
        None,
        &LocationRequest {
            include: Some(vec![include(None, "src/api", LocationMode::Subtree)]),
            exclude: Vec::new(),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, EvidenceRefused::LocationFolderRequired);
    assert_eq!(
        refused.details,
        Some(ErrorDetails::Candidates {
            names: vec![
                "folder:idx_01010101010101010101010101010101".into(),
                "folder:idx_02020202020202020202020202020202".into(),
            ]
        })
    );
}

/// B2: a requested exclusion is located in the base like an inclusion, and a
/// saved exclusion of one group is not reopened by another group's arm.
#[test]
fn exclusions_are_located_in_the_base_and_saved_ones_hold_across_groups() {
    let mut listing = listing();
    let refused = resolve(
        &listing,
        &team(),
        ReadAudience::Owner,
        None,
        &LocationRequest {
            include: None,
            exclude: vec![LocationSelector {
                folder: Some("Payments".into()),
                path: "docs".into(),
            }],
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, EvidenceRefused::LocationNotFound);
    let excluded = resolve(
        &listing,
        &team(),
        ReadAudience::Owner,
        None,
        &LocationRequest {
            include: None,
            exclude: vec![LocationSelector {
                folder: Some("Payments".into()),
                path: "src/old".into(),
            }],
        },
    )
    .unwrap();
    let payments = excluded.member(PAYMENTS).unwrap();
    assert_eq!(payments.excluded, [at(PAYMENTS, PAYMENTS_ROOT, "src/old")]);
    assert_eq!(
        payments.member.exclude,
        [
            at(PAYMENTS, PAYMENTS_ROOT, "src/old"),
            at(PAYMENTS, PAYMENTS_ROOT, "src/vendor"),
        ]
    );
    assert_eq!(
        payments.base.exclude,
        [at(PAYMENTS, PAYMENTS_ROOT, "src/vendor")]
    );

    // A second group grants all of `src` with no exclusion.
    let wide = rule(
        PAYMENTS_GROUP,
        at(PAYMENTS, PAYMENTS_ROOT, "src"),
        RuleMode::Subtree,
    );
    listing.projects[1].group = GroupSummary::of(std::slice::from_ref(&wide));
    listing.memberships.push(GroupMember {
        project_id: PAYMENTS_GROUP,
        index_id: PAYMENTS,
        revision: CatalogRevision::INITIAL,
        rules: vec![wide],
    });
    let both = resolve(
        &listing,
        &BaseChoice {
            folders: Vec::new(),
            groups: vec![TEAM, PAYMENTS_GROUP],
        },
        ReadAudience::Owner,
        None,
        &LocationRequest::default(),
    )
    .unwrap();
    let payments = both.member(PAYMENTS).unwrap();
    assert_eq!(
        payments.member.exclude,
        [at(PAYMENTS, PAYMENTS_ROOT, "src/vendor")]
    );
    assert!(
        !payments
            .member
            .covers(&at(PAYMENTS, PAYMENTS_ROOT, "src/vendor/lib.rs"))
    );
}

/// B7: an agent's group review covers only the members it may read. A rule
/// in a member that is off only restricts the answer.
#[test]
fn an_agent_is_not_refused_for_a_rule_in_a_member_it_cannot_read() {
    let mut listing = listing();
    listing.projects[0].group.review = vec![airk_core::group_rules::RuleReview {
        id: RuleId::group(TEAM, &at(EXPORTER, EXPORTER_ROOT, ""), RuleMode::Subtree),
        review: airk_core::group_rules::RuleReviewReason::LocationMissing,
    }];
    let snapshot = availability();
    let resolution = resolve(
        &listing,
        &team(),
        ReadAudience::Agent,
        Some(&snapshot),
        &LocationRequest::default(),
    )
    .unwrap();
    assert!(resolution.restricted);
    assert_eq!(resolution.members.len(), 1);
    assert_eq!(resolution.members[0].index.id, PAYMENTS);
    // The owner reads Exporter too, so the same rule refuses the owner.
    assert_eq!(
        code(resolve(
            &listing,
            &team(),
            ReadAudience::Owner,
            None,
            &LocationRequest::default(),
        )),
        EvidenceRefused::GroupReviewRequired
    );
}

/// B6: an adapter's held subset narrows the base before any selector is
/// resolved, so a path both members can spell is unique inside it. The
/// caller's `index_ids` must lie in the base and in the held subset.
#[test]
fn a_held_subset_narrows_the_base_before_any_selector_resolves() {
    let listing = listing();
    let ask = LocationRequest {
        include: Some(vec![include(None, "src/api", LocationMode::Subtree)]),
        exclude: Vec::new(),
    };
    let held = [PAYMENTS];
    let narrowed = resolve_within(
        &listing,
        &team(),
        Within {
            held: Some(&held),
            requested: None,
        },
        ReadAudience::Owner,
        None,
        &ask,
    )
    .unwrap();
    assert_eq!(narrowed.members.len(), 1);
    assert_eq!(
        narrowed.member(PAYMENTS).unwrap().member.arms,
        [arm(at(PAYMENTS, PAYMENTS_ROOT, "src/api"))]
    );
    assert_eq!(
        narrowed
            .scope
            .members
            .iter()
            .map(|member| member.index_id)
            .collect::<Vec<_>>(),
        [PAYMENTS]
    );
    let requested = [EXPORTER];
    let chosen = resolve_within(
        &listing,
        &team(),
        Within {
            held: None,
            requested: Some(&requested),
        },
        ReadAudience::Owner,
        None,
        &LocationRequest::default(),
    )
    .unwrap();
    assert_eq!(chosen.members.len(), 1);
    assert!(chosen.member(EXPORTER).is_some());
    let outside = IndexId::from_identity(Incarnation::from_bytes([9; 16]));
    for (held, requested) in [
        (Some(&[PAYMENTS][..]), Some(&[EXPORTER][..])),
        (None, Some(&[outside][..])),
        (None, Some(&[][..])),
    ] {
        assert_eq!(
            code(resolve_within(
                &listing,
                &team(),
                Within { held, requested },
                ReadAudience::Owner,
                None,
                &LocationRequest::default(),
            )),
            EvidenceRefused::InvalidArguments
        );
    }
}

/// A folder tree starts at a directory inside the selection or above part of
/// it. Neither a directory beside it nor an excluded one counts.
#[test]
fn a_tree_starts_inside_or_above_what_the_read_selects() {
    let listing = listing();
    let request = LocationRequest {
        include: None,
        exclude: vec![LocationSelector {
            folder: Some("Payments".into()),
            path: "src/generated".into(),
        }],
    };
    let start = |folder, path| {
        proved(
            ReadSelection {
                listing: &listing,
                base: &team(),
                within: Within::default(),
                audience: ReadAudience::Owner,
                availability: None,
                request: &request,
                target: Target::Directory { folder, path },
            },
            &|_| true,
        )
        .0
        .map(|resolution| {
            let (read, at) = resolution.target().unwrap();
            (read.index.id, at.clone())
        })
    };
    for path in ["src", "src/api", "."] {
        let expected = at(PAYMENTS, PAYMENTS_ROOT, if path == "." { "" } else { path });
        assert_eq!(
            start(Some("Payments"), path).unwrap(),
            (PAYMENTS, expected),
            "{path}"
        );
    }
    for path in ["docs", "src/vendor", "src/generated/api", "@shared"] {
        assert_eq!(
            code(start(Some("Payments"), path)),
            EvidenceRefused::LocationNotFound,
            "{path}"
        );
    }
    // Both folders can hold `src`, so the caller must say which one.
    assert_eq!(
        code(start(None, "src")),
        EvidenceRefused::LocationFolderRequired
    );
    // Only Exporter holds `docs`.
    assert_eq!(start(None, "docs").unwrap().0, EXPORTER);
    assert_eq!(
        code(start(Some("Ledger"), "src")),
        EvidenceRefused::ScopeNameUnknown
    );
}

/// The folder tree request of the read contract's worked example. Both digests
/// come from a script that shares no code with AIRK.
#[test]
fn the_worked_tree_example_keeps_its_scope_and_request() {
    let folder = "idx_11111111111111111111111111111111";
    let source = "src_33333333333333333333333333333333";
    let mut listing = listing();
    listing.indexes[1].id = folder.parse().unwrap();
    listing.indexes[1].source_revision = CatalogRevision::try_from(3).unwrap();
    listing.sources[2].index_id = folder.parse().unwrap();
    listing.sources[2].id = source.parse().unwrap();
    let request: airk_core::location_tree::LocationTreeRequest =
        serde_json::from_value(serde_json::json!({
            "base": {"kind": "named", "name": "folder:Exporter"},
            "locations": {
                "include": [{"mode": "subtree", "at": {"path": "src"}}],
                "exclude": [{"path": "src/generated"}],
            },
            "input": {"parent": null, "depth": 1, "repositories_only": false, "limit": 32},
            "read_attempt": {
                "schema": 1, "request_id": "11111111111111111111111111111111",
                "clock": "unix_monotonic", "expires_monotonic_ns": 9, "remaining_ns": 9,
            },
        }))
        .unwrap();
    let resolution = resolve(
        &listing,
        &named_base(&listing, "folder:Exporter").unwrap(),
        ReadAudience::Owner,
        None,
        &request.locations,
    )
    .unwrap();
    assert_eq!(
        resolution.scope.digest().unwrap().to_string(),
        "c531304a3bc55591d462b1de2c22de44b5ef0f1d7b585ef0479fc83b3e89590f"
    );
    assert_eq!(
        request
            .digest(&request.limits.settle().unwrap())
            .unwrap()
            .to_string(),
        "19230b6ebd4009689bde98aa46e2c7bcecafb47e1d2609c30b26ceed0d96edfe"
    );
}

/// Without its alias, the same spelling names an ordinary path of the primary
/// root. The scope is then another one, so a page token issued before the
/// removal is stale.
#[test]
fn a_removed_alias_changes_the_scope_that_a_page_token_binds() {
    let mut listing = listing();
    let read = |listing: &CatalogListing| {
        let request = LocationRequest {
            include: Some(vec![include(None, "@shared/lib", LocationMode::Subtree)]),
            exclude: Vec::new(),
        };
        resolve(listing, &payments(), ReadAudience::Owner, None, &request).unwrap()
    };
    let before = read(&listing);
    assert_eq!(
        before.members[0].included,
        [at(PAYMENTS, SHARED_ROOT, "lib")]
    );
    listing.sources.retain(|source| source.id != SHARED_ROOT);
    let after = read(&listing);
    assert_eq!(
        after.members[0].included,
        [at(PAYMENTS, PAYMENTS_ROOT, "@shared/lib")]
    );
    assert_ne!(
        before.scope.digest().unwrap(),
        after.scope.digest().unwrap()
    );
}

/// Every fact that decides what a read reaches changes its scope, whichever
/// way the caller typed it. A reconnect, which resolves the same facts again,
/// does not.
#[test]
fn each_fact_behind_a_selection_changes_the_scope_and_a_reconnect_does_not() {
    let next = CatalogRevision::try_from(2_u64).unwrap();
    // The catalog is at the later revision throughout, which by itself says
    // nothing about what a read reaches.
    let listed = || CatalogListing {
        revision: Some(next),
        ..listing()
    };
    let first = listed();
    let agent = availability();
    let request = |include: LocationInclude, exclude: &[&str]| LocationRequest {
        include: Some(vec![include]),
        exclude: exclude
            .iter()
            .map(|path| LocationSelector {
                folder: Some("Payments".into()),
                path: (*path).into(),
            })
            .collect(),
    };
    let typed = |path, mode| include(Some("Payments"), path, mode);
    let asked = request(typed("src/api", LocationMode::Subtree), &["src/api/old"]);
    let digest =
        |listing: &CatalogListing, agent: &AvailabilitySnapshot, asked: &LocationRequest| {
            resolve(listing, &team(), ReadAudience::Agent, Some(agent), asked)
                .unwrap()
                .scope
                .digest()
                .unwrap()
        };
    let before = digest(&first, &agent, &asked);
    assert_eq!(digest(&listed(), &availability(), &asked), before);
    assert_eq!(digest(&listing(), &agent, &asked), before);

    type Change = fn(&mut CatalogListing, CatalogRevision);
    let changes: [(&str, Change); 3] = [
        ("source revision", |listing, next| {
            listing.indexes[0].source_revision = next;
        }),
        ("source policy", |listing, next| {
            listing.indexes[0].policy = Some(PolicyReference {
                epoch: next,
                digest: Sha256Digest::from_bytes([9; 32]),
            });
        }),
        // The group's revision binds a rule that was saved in it, and its
        // members are published at that revision.
        ("saved exclusion", |listing, next| {
            listing.memberships[0].rules.push(rule(
                TEAM,
                at(PAYMENTS, PAYMENTS_ROOT, "src/api/v1"),
                RuleMode::Exclude,
            ));
            listing.projects[0].group = GroupSummary::of(
                &[
                    listing.memberships[0].rules.clone(),
                    listing.memberships[1].rules.clone(),
                ]
                .concat(),
            );
            listing.projects[0].scope_revision = next;
            for member in &mut listing.memberships {
                member.revision = next;
            }
        }),
    ];
    let mut seen = BTreeSet::from([before]);
    for (name, change) in changes {
        let mut changed = listed();
        change(&mut changed, next);
        assert!(seen.insert(digest(&changed, &agent, &asked)), "{name}");
    }
    let mut fence = availability();
    fence.revision = 42;
    assert!(seen.insert(digest(&first, &fence, &asked)), "fence");
    for (name, asked) in [
        (
            "another path",
            request(typed("src/app", LocationMode::Subtree), &["src/api/old"]),
        ),
        (
            "no exclusion",
            request(typed("src/api", LocationMode::Subtree), &[]),
        ),
        (
            "another exclusion",
            request(typed("src/api", LocationMode::Subtree), &["src/api/new"]),
        ),
        (
            "a repository",
            request(typed("src/api", LocationMode::Repository), &["src/api/old"]),
        ),
    ] {
        assert!(seen.insert(digest(&first, &agent, &asked)), "{name}");
    }
}

/// A selection of the team's folders, of which only some places are published.
fn located(
    listing: &CatalogListing,
    availability: Option<&AvailabilitySnapshot>,
    request: &LocationRequest,
    target: Target<'_>,
    published: &[Location],
) -> (Resolved<Resolution>, Vec<MemberProof>) {
    proved(
        ReadSelection {
            listing,
            base: &team(),
            within: Within::default(),
            audience: if availability.is_some() {
                ReadAudience::Agent
            } else {
                ReadAudience::Owner
            },
            availability,
            request,
            target,
        },
        &|at| published.contains(at),
    )
}

/// The one folder that publishes a bare path is its folder. Two that do are
/// ambiguous, and none is not found.
#[test]
fn publications_decide_which_folder_a_bare_path_is_in() {
    let listing = listing();
    let bare = LocationRequest {
        include: Some(vec![include(None, "src/api", LocationMode::Subtree)]),
        exclude: Vec::new(),
    };
    let ours = at(PAYMENTS, PAYMENTS_ROOT, "src/api");
    let theirs = at(EXPORTER, EXPORTER_ROOT, "src/api");
    for (published, expected) in [
        (vec![ours.clone()], Ok(PAYMENTS)),
        (vec![theirs.clone()], Ok(EXPORTER)),
        (
            vec![ours.clone(), theirs.clone()],
            Err(EvidenceRefused::LocationFolderRequired),
        ),
        (Vec::new(), Err(EvidenceRefused::LocationNotFound)),
    ] {
        let (resolved, asked) = located(&listing, None, &bare, Target::Selection, &published);
        // Both folders answered, each for its own place and under its base.
        assert_eq!(asked.len(), 2);
        assert_eq!(
            asked[0].base.arms,
            [arm(at(PAYMENTS, PAYMENTS_ROOT, "src"))]
        );
        assert_eq!(asked[0].member.selection, asked[0].base);
        match expected {
            Ok(folder) => assert_eq!(resolved.unwrap().members[0].index.id, folder),
            Err(refused) => assert_eq!(code(resolved), refused),
        }
        // The same path as Read's own target.
        let (resolved, _) = located(
            &listing,
            None,
            &LocationRequest::default(),
            Target::File {
                folder: None,
                path: "src/api",
            },
            &published,
        );
        match expected {
            Ok(folder) => {
                let resolution = resolved.unwrap();
                assert_eq!(resolution.target().unwrap().0.index.id, folder);
                assert_eq!(resolution.members.len(), 2);
            }
            Err(refused) => assert_eq!(code(resolved), refused),
        }
    }
}

/// A folder that cannot answer still counts as a place the path may be in.
#[test]
fn a_silent_folder_is_not_evidence_that_it_lacks_a_path() {
    let listing = listing();
    let request = LocationRequest {
        include: Some(vec![include(None, "src/api", LocationMode::Subtree)]),
        exclude: Vec::new(),
    };
    let base = team();
    let selection = ReadSelection {
        listing: &listing,
        base: &base,
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request: &request,
        target: Target::Selection,
    };
    let Step::Prove { proofs: asked, .. } = selection.step(&Proofs::default()).unwrap() else {
        panic!("two folders can hold it");
    };
    let settle = |payments: Option<EvidenceMemberReply>, exporter| {
        let mut proofs = Proofs::default();
        proofs.record(&asked[0], payments)?;
        proofs.record(&asked[1], exporter)?;
        selection.step(&proofs)
    };
    let held = |proof: &MemberProof| answer(proof, &|_| true);
    let absent = |proof: &MemberProof| answer(proof, &|_| false);
    assert_eq!(
        code(settle(held(&asked[0]), None)),
        EvidenceRefused::LocationFolderRequired
    );
    let Step::Done(only) = settle(absent(&asked[0]), None).unwrap() else {
        panic!("one folder may hold it");
    };
    assert_eq!(only.members[0].index.id, EXPORTER);
    // Nothing published is an answer: the path is not there.
    let Step::Done(only) = settle(held(&asked[0]), Some(EvidenceMemberReply::Unpublished)).unwrap()
    else {
        panic!("one folder holds it");
    };
    assert_eq!(only.members[0].index.id, PAYMENTS);
}

/// A read is about the folder that it names, or about the only one that can
/// still hold its path. Without either it is about none.
#[test]
fn a_file_read_is_about_one_folder_or_none() {
    let listing = listing();
    let base = team();
    let asked = |exclude: &[&str], folder, path| {
        let request = LocationRequest {
            include: None,
            exclude: exclude.iter().map(|path| selector(None, path)).collect(),
        };
        let selection = ReadSelection {
            listing: &listing,
            base: &base,
            within: Within::default(),
            audience: ReadAudience::Owner,
            availability: None,
            request: &request,
            target: Target::File { folder, path },
        };
        match selection.step(&Proofs::default()).unwrap() {
            Step::Prove { proofs, target, .. } => (proofs, target),
            Step::Done(_) => panic!("two folders can hold a typed place"),
        }
    };
    // Both folders can hold the path, and Payments answers first.
    let (proofs, target) = asked(&[], None, "src/plan.md");
    let after = |answers: [Option<bool>; 2]| {
        let mut known = Proofs::default();
        for (proof, held) in proofs.iter().zip(answers) {
            let reply = held.and_then(|held| answer(proof, &|_| held));
            known.record(proof, reply).unwrap();
        }
        target.only(&known)
    };
    let (yes, no) = (Some(true), Some(false));
    assert_eq!(target.only(&Proofs::default()), None);
    assert_eq!(after([no, no]), None);
    assert_eq!(after([yes, yes]), None);
    assert_eq!(after([yes, None]), None);
    assert_eq!(after([no, yes]), Some(EXPORTER));
    assert_eq!(after([no, None]), Some(EXPORTER));
    assert_eq!(after([yes, no]), Some(PAYMENTS));
    // An exclusion that both can hold is asked before the path is. Team takes
    // only `src` of Payments.
    let first = |folder, path| asked(&["src/api"], folder, path).1.only(&Proofs::default());
    assert_eq!(first(None, "src/plan.md"), None);
    assert_eq!(first(None, "docs/plan.md"), Some(EXPORTER));
    for path in ["src/plan.md", "docs/plan.md"] {
        assert_eq!(first(Some("Payments"), path), Some(PAYMENTS));
    }
    assert_eq!(first(Some("Ledger"), "docs/plan.md"), None);
}

/// A cited place is refused before any folder is asked when its path is how the
/// folder spells a place of another root, when it lies outside the base, or
/// when its root is unknown.
#[test]
fn a_cited_place_is_in_the_root_that_it_names() {
    let listing = listing();
    let request = LocationRequest::default();
    let located = |base: &BaseChoice, index_id, root, path: &str| {
        let cited = at(index_id, root, path);
        let selection = ReadSelection {
            listing: &listing,
            base,
            within: Within::default(),
            audience: ReadAudience::Owner,
            availability: None,
            request: &request,
            target: Target::Place {
                at: &cited,
                everywhere: false,
            },
        };
        match selection.step(&Proofs::default()) {
            Ok(Step::Done(resolution)) => Ok(resolution.target == Some(cited)),
            Ok(Step::Prove { .. }) => panic!("a cited place is not looked for"),
            Err(refused) => Err(refused.code),
        }
    };
    let (alone, team) = (payments(), team());
    let missing = Err(EvidenceRefused::ReferenceNotFound);
    let own = located(&alone, PAYMENTS, PAYMENTS_ROOT, "notes/plan.md");
    assert_eq!(own, Ok(true));
    let shared = located(&alone, PAYMENTS, SHARED_ROOT, "notes/plan.md");
    assert_eq!(shared, Ok(true));
    // `@shared/notes/plan.md` is how Payments spells the file above.
    let other = located(&alone, PAYMENTS, PAYMENTS_ROOT, "@shared/notes/plan.md");
    assert_eq!(other, missing);
    // No root has this alias, so it is a folder's own name.
    let named = located(&alone, PAYMENTS, PAYMENTS_ROOT, "@types/plan.md");
    assert_eq!(named, Ok(true));
    let unknown = located(&alone, PAYMENTS, EXPORTER_ROOT, "src/plan.md");
    assert_eq!(unknown, missing);
    let outside = located(&team, PAYMENTS, PAYMENTS_ROOT, "docs/plan.md");
    assert_eq!(outside, missing);
    let excluded = located(&team, PAYMENTS, PAYMENTS_ROOT, "src/vendor/plan.md");
    assert_eq!(excluded, missing);
}

/// The proofs of a read keep the publications they rest on, and one folder
/// never answers from two of them.
#[test]
fn a_read_binds_the_publications_that_proved_it() {
    let listing = listing();
    let request = LocationRequest {
        include: Some(vec![include(None, "src/api", LocationMode::Subtree)]),
        exclude: Vec::new(),
    };
    let base = team();
    let selection = ReadSelection {
        listing: &listing,
        base: &base,
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request: &request,
        target: Target::Selection,
    };
    let Step::Prove {
        folders,
        proofs: asked,
        ..
    } = selection.step(&Proofs::default()).unwrap()
    else {
        panic!("two folders can hold it");
    };
    assert_eq!(folders, [PAYMENTS, EXPORTER]);
    let mut proofs = Proofs::default();
    proofs
        .record(&asked[0], answer(&asked[0], &|_| true))
        .unwrap();
    proofs
        .record(&asked[1], answer(&asked[1], &|_| false))
        .unwrap();
    let publication = |index_id, revision| MemberPublication { index_id, revision };
    assert_eq!(
        proofs.publications(),
        [
            publication(PAYMENTS, Some(revision_of(PAYMENTS))),
            publication(EXPORTER, Some(revision_of(EXPORTER))),
        ]
    );
    // Only Payments is read. Exporter's publication still belongs to it.
    let read = vec![publication(PAYMENTS, Some(revision_of(PAYMENTS)))];
    assert_eq!(
        airk_core::read_scope::read_publications(&proofs.publications(), read),
        Some(proofs.publications())
    );
    let moved = vec![publication(PAYMENTS, Some(revision_of(EXPORTER)))];
    assert_eq!(
        airk_core::read_scope::read_publications(&proofs.publications(), moved),
        None
    );
    assert_eq!(
        code(proofs.record(&asked[0], Some(EvidenceMemberReply::Unpublished))),
        EvidenceRefused::ScopedReadUnavailable
    );
}

/// A typed location is proved also in a folder that returns nothing: one that
/// the inclusions leave out, and one that Read or a tree does not start in.
#[test]
fn every_typed_location_is_proved_in_its_own_folder() {
    let listing = listing();
    let ours = at(PAYMENTS, PAYMENTS_ROOT, "src/api");
    let theirs = at(EXPORTER, EXPORTER_ROOT, "old");
    let request = LocationRequest {
        include: Some(vec![include(
            Some("Payments"),
            "src/api",
            LocationMode::Subtree,
        )]),
        exclude: vec![LocationSelector {
            folder: Some("Exporter".into()),
            path: "old".into(),
        }],
    };
    let whole = LocationRequest {
        include: None,
        ..request.clone()
    };
    let file = Target::File {
        folder: Some("Payments"),
        path: "src/api",
    };
    let tree = Target::Directory {
        folder: Some("Payments"),
        path: "src/api",
    };
    for (request, target) in [
        (&request, Target::Selection),
        (&request, file),
        (&request, tree),
        (&whole, file),
        (&whole, tree),
    ] {
        let (resolved, asked) = located(
            &listing,
            None,
            request,
            target,
            &[ours.clone(), theirs.clone()],
        );
        let resolution = resolved.unwrap();
        assert!(resolution.unproved.is_empty());
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].member.excluded, std::slice::from_ref(&theirs));
        // The missing exclusion refuses, whatever else is valid.
        let (resolved, _) = located(&listing, None, request, target, std::slice::from_ref(&ours));
        assert_eq!(code(resolved), EvidenceRefused::LocationNotFound);
    }
}

/// An overview centers on one place and reads every member. The place is in
/// the one folder that publishes it, as a file or as a directory, and a typed
/// location is proved by the member that returns something.
#[test]
fn a_center_is_one_place_and_every_member_is_read() {
    let listing = listing();
    let whole = LocationRequest::default();
    let ours = at(PAYMENTS, PAYMENTS_ROOT, "src/api");
    let theirs = at(EXPORTER, EXPORTER_ROOT, "src/api");
    let center = |folder| Target::Center {
        folder,
        path: "src/api",
    };
    let (resolved, asked) = located(
        &listing,
        None,
        &whole,
        center(Some("Payments")),
        &[ours.clone(), theirs.clone()],
    );
    let resolution = resolved.unwrap();
    assert_eq!(resolution.target().unwrap().1, &ours);
    assert_eq!(resolution.members.len(), 2);
    // One folder can hold it, so its own worker proves it.
    assert!(asked.is_empty());

    let (resolved, asked) = located(
        &listing,
        None,
        &whole,
        center(None),
        std::slice::from_ref(&theirs),
    );
    let resolution = resolved.unwrap();
    assert_eq!(resolution.target().unwrap().1, &theirs);
    assert_eq!(resolution.members.len(), 2);
    assert_eq!(asked.len(), 2);
    for proof in &asked {
        // A directory counts as well as a file.
        let MemberOperation::Locate { files, .. } = &proof.member.operation else {
            panic!("a place is located");
        };
        assert!(!files);
    }
    for (published, refused) in [
        (vec![ours, theirs], EvidenceRefused::LocationFolderRequired),
        (vec![], EvidenceRefused::LocationNotFound),
    ] {
        let (resolved, _) = located(&listing, None, &whole, center(None), &published);
        let error = resolved.unwrap_err();
        assert_eq!((error.code, error.target), (refused, true));
    }
    // Outside what the read selects, or above it: only a tree starts there.
    let narrow = LocationRequest {
        include: Some(vec![include(
            Some("Payments"),
            "src/api/v2",
            LocationMode::Subtree,
        )]),
        exclude: Vec::new(),
    };
    let (resolved, _) = located(&listing, None, &narrow, center(None), &[]);
    let error = resolved.unwrap_err();
    assert_eq!(
        (error.code, error.target),
        (EvidenceRefused::LocationNotFound, true)
    );
    // The same code from a typed row, which the base does not reach, says so.
    for request in [
        LocationRequest {
            include: Some(vec![include(
                Some("Payments"),
                "docs",
                LocationMode::Subtree,
            )]),
            exclude: Vec::new(),
        },
        LocationRequest {
            include: None,
            exclude: vec![LocationSelector {
                folder: Some("Payments".into()),
                path: "docs".into(),
            }],
        },
    ] {
        let (resolved, _) = located(&listing, None, &request, center(Some("Payments")), &[]);
        let error = resolved.unwrap_err();
        assert_eq!(
            (error.code, error.target),
            (EvidenceRefused::LocationNotFound, false)
        );
    }

    // Every member is read, so each proves its typed locations itself.
    let excluded = LocationRequest {
        include: None,
        exclude: vec![LocationSelector {
            folder: Some("Exporter".into()),
            path: "old".into(),
        }],
    };
    let (resolved, asked) = located(&listing, None, &excluded, center(Some("Payments")), &[]);
    assert_eq!(resolved.unwrap().members.len(), 2);
    assert!(asked.is_empty());
}

/// An alias on a root that agents never reach does not claim a spelling that
/// another folder has as an ordinary directory.
#[test]
fn a_withheld_alias_does_not_hide_another_folders_path() {
    let listing = listing();
    let request = LocationRequest {
        include: Some(vec![include(None, "@shared/lib", LocationMode::Subtree)]),
        exclude: Vec::new(),
    };
    let folder = |index_id, roots: &[SourceRootId], exclusions| FolderPolicy {
        index_id,
        roots: roots.iter().copied().collect(),
        available: true,
        exclusions,
    };
    let both = BaseChoice {
        folders: vec![PAYMENTS, EXPORTER],
        groups: Vec::new(),
    };
    let resolved = |exclusions| {
        let snapshot = AvailabilitySnapshot::project(
            41,
            &[
                folder(PAYMENTS, &[PAYMENTS_ROOT, SHARED_ROOT], exclusions),
                folder(EXPORTER, &[EXPORTER_ROOT], Vec::new()),
            ],
            &[],
            &BTreeSet::new(),
        );
        resolve(
            &listing,
            &both,
            ReadAudience::Agent,
            Some(&snapshot),
            &request,
        )
        .unwrap()
    };
    assert_eq!(resolved(Vec::new()).members[0].index.id, PAYMENTS);
    let withheld = resolved(vec![at(PAYMENTS, SHARED_ROOT, "")]);
    assert_eq!(withheld.members[0].index.id, EXPORTER);
    assert_eq!(
        withheld.members[0].included,
        [at(EXPORTER, EXPORTER_ROOT, "@shared/lib")]
    );
}

/// An alias takes a spelling from the other folders only where its own folder
/// proves the place, inside what the caller may read there. Otherwise the
/// ordinary directory of the same name is the answer.
#[test]
fn an_alias_claims_a_spelling_only_where_its_place_is_proved() {
    let alias = at(PAYMENTS, SHARED_ROOT, "lib");
    let literal = at(EXPORTER, EXPORTER_ROOT, "@shared/lib");
    let request = LocationRequest {
        include: Some(vec![include(None, "@shared/lib", LocationMode::Subtree)]),
        exclude: Vec::new(),
    };
    let mut listing = listing();
    let base = BaseChoice {
        folders: vec![PAYMENTS, EXPORTER],
        groups: Vec::new(),
    };
    let read = |listing: &CatalogListing,
                base: &BaseChoice,
                availability: Option<&AvailabilitySnapshot>,
                published: &[Location]| {
        let (resolved, asked) = proved(
            ReadSelection {
                listing,
                base,
                within: Within::default(),
                audience: if availability.is_some() {
                    ReadAudience::Agent
                } else {
                    ReadAudience::Owner
                },
                availability,
                request: &request,
                target: Target::Selection,
            },
            &|at| published.contains(at),
        );
        let places = |proof: &MemberProof| match &proof.member.operation {
            MemberOperation::Locate { at, .. } => at.len(),
            _ => 0,
        };
        let asked = asked.iter().map(places).sum::<usize>();
        let arm = resolved.map(|found| found.members[0].included.clone());
        (arm.map_err(|refused| refused.code), asked)
    };
    // Both folders are asked, each about its own place.
    for (published, expected) in [
        (
            vec![alias.clone(), literal.clone()],
            Ok(vec![alias.clone()]),
        ),
        (vec![alias.clone()], Ok(vec![alias.clone()])),
        (vec![literal.clone()], Ok(vec![literal.clone()])),
        (vec![], Err(EvidenceRefused::LocationNotFound)),
    ] {
        assert_eq!(read(&listing, &base, None, &published), (expected, 2));
    }
    let both = [alias.clone(), literal.clone()];
    // The aliased root is admitted, and this place in it is denied.
    let folder = |index_id, roots: &[SourceRootId], exclusions| FolderPolicy {
        index_id,
        roots: roots.iter().copied().collect(),
        available: true,
        exclusions,
    };
    let denied = AvailabilitySnapshot::project(
        41,
        &[
            folder(PAYMENTS, &[PAYMENTS_ROOT, SHARED_ROOT], vec![alias.clone()]),
            folder(EXPORTER, &[EXPORTER_ROOT], Vec::new()),
        ],
        &[],
        &BTreeSet::new(),
    );
    assert_eq!(
        read(&listing, &base, Some(&denied), &both),
        (Ok(vec![literal.clone()]), 0)
    );
    // The group reads another part of the aliased root only.
    listing.memberships[0].rules.push(rule(
        TEAM,
        at(PAYMENTS, SHARED_ROOT, "docs"),
        RuleMode::Subtree,
    ));
    listing.projects[0].group = GroupSummary::of(
        &[
            listing.memberships[0].rules.clone(),
            listing.memberships[1].rules.clone(),
        ]
        .concat(),
    );
    assert_eq!(read(&listing, &team(), None, &both), (Ok(vec![literal]), 0));
}

/// A denial holds for every spelling that may name its directory, and it
/// refuses exactly as an absent path does. The owner's exclusions and paths
/// stay distinct by case.
#[test]
fn a_denial_covers_every_spelling_of_its_directory() {
    let listing = listing();
    let snapshot = AvailabilitySnapshot::project(
        41,
        &[FolderPolicy {
            index_id: PAYMENTS,
            roots: [PAYMENTS_ROOT, SHARED_ROOT].into(),
            available: true,
            exclusions: vec![
                at(PAYMENTS, PAYMENTS_ROOT, "build"),
                at(PAYMENTS, PAYMENTS_ROOT, "caf\u{e9}"),
            ],
        }],
        &[],
        &BTreeSet::new(),
    );
    let ask = |path: &str| LocationRequest {
        include: Some(vec![include(None, path, LocationMode::Subtree)]),
        exclude: Vec::new(),
    };
    for path in ["build", "Build/api", "BUILD", "cafe\u{301}/menu"] {
        assert_eq!(
            code(resolve(
                &listing,
                &payments(),
                ReadAudience::Agent,
                Some(&snapshot),
                &ask(path),
            )),
            EvidenceRefused::LocationNotFound,
            "{path}"
        );
        assert!(resolve(&listing, &payments(), ReadAudience::Owner, None, &ask(path),).is_ok());
    }
    let agent = resolve(
        &listing,
        &payments(),
        ReadAudience::Agent,
        Some(&snapshot),
        &LocationRequest::default(),
    )
    .unwrap();
    assert!(agent.restricted && !agent.members[0].whole_folder());
    let member = &agent.members[0].member;
    assert!(!member.covers(&at(PAYMENTS, PAYMENTS_ROOT, "Build/payments.rs")));
    assert!(member.covers(&at(PAYMENTS, PAYMENTS_ROOT, "builder/payments.rs")));
}

/// A group that only leaves a directory out of a folder still leaves it out
/// when another group, or the folder itself, brings the folder in.
#[test]
fn an_exclusion_holds_where_its_own_group_includes_nothing() {
    let mut listing = listing();
    let only = vec![
        rule(
            PAYMENTS_GROUP,
            at(EXPORTER, EXPORTER_ROOT, ""),
            RuleMode::Subtree,
        ),
        rule(
            PAYMENTS_GROUP,
            at(PAYMENTS, PAYMENTS_ROOT, "src/private"),
            RuleMode::Exclude,
        ),
    ];
    listing.projects[1].group = GroupSummary::of(&only);
    for (index_id, rule) in [(EXPORTER, &only[0]), (PAYMENTS, &only[1])] {
        listing.memberships.push(GroupMember {
            project_id: PAYMENTS_GROUP,
            index_id,
            revision: CatalogRevision::INITIAL,
            rules: vec![rule.clone()],
        });
    }
    for (folders, groups) in [
        (vec![], vec![TEAM, PAYMENTS_GROUP]),
        (vec![], vec![PAYMENTS_GROUP, TEAM]),
        (vec![PAYMENTS], vec![PAYMENTS_GROUP]),
    ] {
        let resolution = resolve(
            &listing,
            &BaseChoice { folders, groups },
            ReadAudience::Owner,
            None,
            &LocationRequest::default(),
        )
        .unwrap();
        let payments = resolution.member(PAYMENTS).unwrap();
        assert!(
            !payments
                .member
                .covers(&at(PAYMENTS, PAYMENTS_ROOT, "src/private/key.rs"))
        );
        assert!(
            payments
                .member
                .covers(&at(PAYMENTS, PAYMENTS_ROOT, "src/lib.rs"))
        );
    }
}

/// A rule in review refuses only a read that holds its folder.
#[test]
fn a_rule_in_review_outside_the_held_folders_does_not_refuse() {
    let mut listing = listing();
    listing.projects[0].group.review = vec![airk_core::group_rules::RuleReview {
        id: RuleId::group(TEAM, &at(EXPORTER, EXPORTER_ROOT, ""), RuleMode::Subtree),
        review: airk_core::group_rules::RuleReviewReason::LocationMissing,
    }];
    let read = |within| {
        resolve_within(
            &listing,
            &team(),
            within,
            ReadAudience::Owner,
            None,
            &LocationRequest::default(),
        )
    };
    let (ours, theirs) = ([PAYMENTS], [EXPORTER]);
    for within in [
        Within {
            held: Some(&ours),
            requested: None,
        },
        Within {
            held: None,
            requested: Some(&ours),
        },
    ] {
        assert_eq!(read(within).unwrap().members[0].index.id, PAYMENTS);
    }
    for within in [
        Within::default(),
        Within {
            held: Some(&theirs),
            requested: None,
        },
        Within {
            held: None,
            requested: Some(&theirs),
        },
    ] {
        assert_eq!(code(read(within)), EvidenceRefused::GroupReviewRequired);
    }
}

/// A refresh covers a read of whole folders only, and names every one of them
/// once: no folder missing, foreign or given twice.
#[test]
fn a_refresh_covers_exactly_the_whole_folders_of_a_base() {
    let refresh = |folders: &[IndexId]| -> Vec<FolderRefresh> {
        (folders.iter())
            .map(|&index_id| FolderRefresh {
                index_id,
                job_id: Sha256Digest::from_bytes([1; 32]),
                attempt: 1,
                publication: RevisionToken {
                    incarnation: Incarnation::from_bytes([2; 16]),
                    generation: 1,
                    revision: Sha256Digest::from_bytes([3; 32]),
                },
            })
            .collect()
    };
    let read = |listing: &CatalogListing, base: &BaseChoice, request: &LocationRequest| {
        resolve(listing, base, ReadAudience::Owner, None, request).unwrap()
    };
    let all = LocationRequest::default();
    let mut listing = listing();
    let folder = read(&listing, &payments(), &all);
    assert!(folder.refreshed_by(&refresh(&[PAYMENTS])));
    for wrong in [
        &[][..],
        &[EXPORTER],
        &[PAYMENTS, EXPORTER],
        &[PAYMENTS, PAYMENTS],
    ] {
        assert!(!folder.refreshed_by(&refresh(wrong)), "{wrong:?}");
    }
    let without = LocationRequest {
        include: None,
        exclude: vec![LocationSelector {
            folder: None,
            path: "docs".into(),
        }],
    };
    assert!(!read(&listing, &payments(), &without).refreshed_by(&refresh(&[PAYMENTS])));

    // Team holds only a part of Payments.
    let both = refresh(&[PAYMENTS, EXPORTER]);
    assert!(!read(&listing, &team(), &all).refreshed_by(&both));
    listing.memberships[0].rules = [PAYMENTS_ROOT, SHARED_ROOT]
        .map(|root| rule(TEAM, at(PAYMENTS, root, ""), RuleMode::Subtree))
        .into();
    let group = read(&listing, &team(), &all);
    assert!(group.refreshed_by(&both));
    for wrong in [&[PAYMENTS][..], &[PAYMENTS, PAYMENTS]] {
        assert!(!group.refreshed_by(&refresh(wrong)), "{wrong:?}");
    }
}

/// The places whose directories a read looks at are the ones that it uses:
/// those that its reader may see, inside what the caller asked for.
#[test]
fn a_read_uses_the_rules_that_its_reader_may_see_and_asked_for() {
    let mut listing = listing();
    let base = team();
    let shared = availability();
    let whole = LocationRequest::default();
    let owner = ReadSelection {
        listing: &listing,
        base: &base,
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request: &whole,
        target: Target::Selection,
    };
    let used = |selection: ReadSelection<'_>| -> Vec<String> {
        let rules = selection.rules_in_use();
        assert!(rules.iter().all(|(group, _)| *group == TEAM));
        rules
            .into_iter()
            .map(|(_, rule)| match rule.at.index_id {
                PAYMENTS => format!("payments:{}", rule.at.path),
                _ => format!("exporter:{}", rule.at.path),
            })
            .collect()
    };
    const SRC: &str = "payments:src";
    const VENDOR: &str = "payments:src/vendor";
    const EXPORTED: &str = "exporter:";
    assert_eq!(used(owner), [SRC, VENDOR, EXPORTED]);
    // Exporter is off for agents. A saved exclusion of a folder that is on stays.
    assert_eq!(
        used(ReadSelection {
            audience: ReadAudience::Agent,
            availability: Some(&shared),
            ..owner
        }),
        [SRC, VENDOR]
    );
    for (held, requested, expected) in [
        (Some(&[PAYMENTS][..]), None, &[SRC, VENDOR][..]),
        (None, Some(&[EXPORTER][..]), &[EXPORTED][..]),
        (Some(&[PAYMENTS][..]), Some(&[EXPORTER][..]), &[][..]),
    ] {
        let within = Within { held, requested };
        assert_eq!(used(ReadSelection { within, ..owner }), expected);
    }
    let ask = |include: Option<(Option<&str>, &str)>, exclude: &[(Option<&str>, &str)]| {
        let selector = |(folder, path): (Option<&str>, &str)| LocationSelector {
            folder: folder.map(Into::into),
            path: path.into(),
        };
        LocationRequest {
            include: include.map(|at| {
                vec![LocationInclude {
                    mode: LocationMode::Subtree,
                    at: selector(at),
                }]
            }),
            exclude: exclude.iter().copied().map(selector).collect(),
        }
    };
    let id = PAYMENTS.to_string();
    for (request, expected) in [
        (
            ask(Some((Some("payments"), "src")), &[]),
            &[SRC, VENDOR][..],
        ),
        (ask(Some((Some(&id), "src/api")), &[]), &[SRC][..]),
        (
            ask(Some((Some("folder:Exporter"), "lib")), &[]),
            &[EXPORTED][..],
        ),
        // Without a folder the path can lie in either.
        (ask(Some((None, "src/api")), &[]), &[SRC, EXPORTED][..]),
        (ask(Some((None, "shared/notes")), &[]), &[EXPORTED][..]),
        (ask(None, &[(Some("Exporter"), "")]), &[SRC, VENDOR][..]),
        (
            ask(None, &[(Some("Payments"), "src/vendor")]),
            &[SRC, EXPORTED][..],
        ),
        // This exclusion may be about the other folder.
        (ask(None, &[(None, "src")]), &[SRC, VENDOR, EXPORTED][..]),
    ] {
        let selection = ReadSelection {
            request: &request,
            ..owner
        };
        assert_eq!(used(selection), expected, "{request:?}");
    }
    let (folder, path) = (Some("Payments"), "src/vendor/lib.rs");
    let place = at(PAYMENTS, PAYMENTS_ROOT, "src/api/pay.rs");
    for (target, expected) in [
        // A reference names one place. Its check looks for the content everywhere.
        (
            Target::Place {
                at: &place,
                everywhere: false,
            },
            &[SRC][..],
        ),
        (
            Target::Place {
                at: &place,
                everywhere: true,
            },
            &[SRC, VENDOR, EXPORTED][..],
        ),
        (Target::File { folder, path }, &[SRC, VENDOR][..]),
        (Target::Directory { folder, path: "" }, &[SRC, VENDOR][..]),
        // Every member is read around a center.
        (
            Target::Center { folder, path },
            &[SRC, VENDOR, EXPORTED][..],
        ),
    ] {
        assert_eq!(used(ReadSelection { target, ..owner }), expected);
    }
    // A stored reason needs no look, and it refuses whoever uses the rule.
    listing.memberships[0].rules[0].review =
        Some(airk_core::group_rules::RuleReviewReason::LocationMissing);
    let again = ReadSelection {
        listing: &listing,
        base: &base,
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request: &whole,
        target: Target::Selection,
    };
    assert_eq!(used(again), [VENDOR, EXPORTED]);
}

/// Adding a folder creates no group. Its plain name is enough for the owner,
/// and for an agent when the folder is available to agents.
#[test]
fn a_folder_without_a_group_is_read_by_its_plain_name() {
    let mut listing = listing();
    listing.projects.clear();
    listing.memberships.clear();
    let base = named_base(&listing, "Payments").unwrap();
    assert_eq!(base, payments());
    let snapshot = availability();
    let whole = LocationRequest::default();
    for (audience, availability) in [
        (ReadAudience::Owner, None),
        (ReadAudience::Agent, Some(&snapshot)),
    ] {
        let resolution = resolve(&listing, &base, audience, availability, &whole).unwrap();
        let members: Vec<_> = resolution
            .members
            .iter()
            .map(|member| {
                let roots: Vec<_> = member
                    .member
                    .arms
                    .iter()
                    .map(|arm| arm.include.at.clone())
                    .collect();
                (member.member.index_id, roots)
            })
            .collect();
        assert_eq!(
            members,
            [(
                PAYMENTS,
                vec![
                    at(PAYMENTS, PAYMENTS_ROOT, ""),
                    at(PAYMENTS, SHARED_ROOT, "")
                ]
            )],
            "{audience:?}"
        );
    }
    // The folder that is off stays closed for the agent under its own name.
    let exporter = named_base(&listing, "Exporter").unwrap();
    assert_eq!(exporter.folders, [EXPORTER]);
    let refused = resolve(
        &listing,
        &exporter,
        ReadAudience::Agent,
        Some(&snapshot),
        &whole,
    );
    assert_eq!(code(refused), EvidenceRefused::ScopedReadUnavailable);
}

// SPDX-License-Identifier: Apache-2.0
//! The scope digest, the page token and the folder tree against hand-written
//! expectations. Every digest below came from a script that shares no code with
//! AIRK and framed the literal bytes itself.
use airk_core::{
    evidence_report::{CoverageGap, CoverageState},
    identity::{RevisionToken, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, SourceRootId},
    location_selection::{Location, LocationArm, LocationMode, LocationSet},
    location_tree::{
        LocationKind, LocationTreeInput, LocationTreeMember, LocationTreeMemberReply,
        LocationTreeReply, LocationTreeRequest, RequestedLimits, RowCoverage, TREE_VERSION,
        TreeAnswer, TreeBuilder, TreeCursor, TreeRead, TreeRefused, TreeRoot, TreeShare, split,
    },
    read_continuation::{ContinuationRefused, ReadLimits, issue, resume, state_digest},
    read_scope::{EffectiveArm, EffectiveScope, EvidenceBase, MemberPublication, ResolvedBase},
    repository_boundaries::SourceBoundaries,
    result_page::ResultTotal,
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn index(digit: &str) -> IndexId {
    format!("idx_{}", digit.repeat(32)).parse().unwrap()
}
fn root(digit: &str) -> SourceRootId {
    format!("src_{}", digit.repeat(32)).parse().unwrap()
}
fn group(digit: &str) -> String {
    format!("prj_{}", digit.repeat(32))
}
fn at(folder: &str, source: &str, path: &str) -> Location {
    Location {
        index_id: index(folder),
        source_root_id: root(source),
        path: path.into(),
    }
}
fn at_root(source_root_id: SourceRootId, path: &str) -> Location {
    Location {
        index_id: index("1"),
        source_root_id,
        path: path.into(),
    }
}
fn digest(byte: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([byte; 32])
}

const REVISION: &str = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555";

fn one_scope() -> Result<EffectiveScope> {
    Ok(serde_json::from_value(json!({
        "audience": "owner",
        "base": {"kind": "folder", "index_id": index("1")},
        "availability_revision": null,
        "members": [{
            "index_id": index("1"), "source_revision": 3, "policy_epoch": 0,
            "policy_digest": null,
            "include": [{"at": at("1", "3", "src"), "repository": null}],
            "exclude": [at("1", "3", "src/generated")],
        }],
    }))?)
}

#[test]
fn the_worked_example_and_its_second_page_match_the_contract() -> Result<()> {
    let scope = one_scope()?;
    assert_eq!(
        scope.digest()?.to_string(),
        "c531304a3bc55591d462b1de2c22de44b5ef0f1d7b585ef0479fc83b3e89590f"
    );
    let state = state_digest(
        &scope.digest()?,
        &[MemberPublication {
            index_id: index("1"),
            revision: Some(REVISION.parse()?),
        }],
        &["airk.location-tree/1"],
    )?;
    assert_eq!(
        state.to_string(),
        "5d4ebf693c9ea4201c23d6d92a8430593af89eadcf4dcd4bc4fd8c6cba7ffd63"
    );
    let first = json!({
        "base": {"kind": "named", "name": "folder:Exporter"},
        "locations": {"include": [{"mode": "subtree", "at": {"path": "src"}}],
            "exclude": [{"path": "src/generated"}]},
        "input": {"parent": null, "depth": 1, "repositories_only": false, "limit": 32},
        "limits": {"time_ms": 120_000, "max_bytes": 262_144},
        "read_attempt": {
            "schema": 1, "request_id": "11111111111111111111111111111111",
            "clock": "unix_monotonic", "expires_monotonic_ns": 9, "remaining_ns": 9,
        },
    });
    let page1 = "p_0119230b6ebd4009689bde98aa46e2c7bc5d4ebf693c9ea4201c23d6d92a84305900000020";
    let mut second = first.clone();
    second["continuation"] = json!(page1);
    // The service default limits and the same explicit values encode equally.
    let mut defaulted = second.clone();
    defaulted
        .as_object_mut()
        .context("object")?
        .remove("limits");
    let mut digests = Vec::new();
    for value in [first.clone(), second, defaulted] {
        let request: LocationTreeRequest = serde_json::from_str(&value.to_string())?;
        let limits = request.limits.settle()?;
        digests.push(request.digest(&limits)?);
    }
    for request in &digests {
        assert_eq!(
            request.to_string(),
            "19230b6ebd4009689bde98aa46e2c7bcecafb47e1d2609c30b26ceed0d96edfe"
        );
    }
    assert_eq!(issue(&digests[0], &state, 32)?, page1);
    assert_eq!(resume(page1, &digests[0], &state, 64), Ok(32));
    assert_eq!(
        issue(&digests[0], &state, 64)?,
        "p_0119230b6ebd4009689bde98aa46e2c7bc5d4ebf693c9ea4201c23d6d92a84305900000040"
    );
    // The token never belongs to the operation input.
    let mut nested = first;
    nested["input"]["continuation"] = json!(page1);
    assert!(serde_json::from_value::<LocationTreeRequest>(nested).is_err());
    Ok(())
}

/// An agent's read of two folders and two groups, its lists out of order.
fn mixed_scope() -> Result<EffectiveScope> {
    Ok(serde_json::from_value(json!({
        "audience": "agent",
        "base": {"kind": "selection", "folders": [index("2"), index("1")], "groups": [
            {"group_id": group("8"), "revision": 2}, {"group_id": group("7"), "revision": 4}]},
        "availability_revision": 19,
        "members": [
            {"index_id": index("2"), "source_revision": 1, "policy_epoch": 0,
             "policy_digest": null,
             "include": [{"at": at("2", "5", ""), "repository": at("2", "5", "")}],
             "exclude": []},
            {"index_id": index("1"), "source_revision": 3, "policy_epoch": 2,
             "policy_digest": "a".repeat(64),
             "include": [
                {"at": at("1", "4", ""), "repository": null},
                {"at": at("1", "3", "apps/payments-api/src"),
                 "repository": at("1", "3", "apps/payments-api")},
                {"at": at("1", "3", "apps"), "repository": null}],
             "exclude": [at("1", "4", "drafts"), at("1", "3", "apps/old")]},
        ],
    }))?)
}

/// Two folders, three arms, two exclusions and a member that was not readable.
#[test]
fn several_members_are_digested_in_one_fixed_order() -> Result<()> {
    let shuffled = mixed_scope()?;
    assert!(
        shuffled.digest().is_err(),
        "only the fixed order is digested"
    );
    let scope = shuffled.canonical()?;
    assert_eq!(
        scope.digest()?.to_string(),
        "141c1d709cc3216e3537d66c7af0a5c241d6567700498d7e9e47ff844e501cfa"
    );
    let publications = [
        MemberPublication {
            index_id: index("1"),
            revision: Some(REVISION.parse()?),
        },
        MemberPublication {
            index_id: index("2"),
            revision: None,
        },
    ];
    let versions = ["airk.location-tree/1", "airk.rank-fusion.rrf-equal/1"];
    let scope = scope.digest()?;
    assert_eq!(
        state_digest(&scope, &publications, &versions)?.to_string(),
        "d8fea7e8b60c585b8a45fc60ca69ed639b0c0dc7545fbed32ab35090d7bb6085"
    );
    let mut reversed = publications.to_vec();
    reversed.reverse();
    assert!(state_digest(&scope, &reversed, &versions).is_err());
    assert!(state_digest(&scope, &publications, &[versions[1], versions[0]]).is_err());
    Ok(())
}

/// Each revision, the policy binding and the availability fence give the scope
/// another digest, and with it a page token's state. The digests come from
/// `scripts/dev/read_vectors.py`.
#[test]
fn a_changed_revision_policy_or_fence_is_another_scope() -> Result<()> {
    let publications = [
        MemberPublication {
            index_id: index("1"),
            revision: Some(REVISION.parse()?),
        },
        MemberPublication {
            index_id: index("2"),
            revision: None,
        },
    ];
    let state = |scope: &Sha256Digest| state_digest(scope, &publications, &["airk.agent.find/2"]);
    let before = mixed_scope()?.canonical()?.digest()?;
    let request = digest(7);
    let token = issue(&request, &state(&before)?, 8)?;
    type Change = fn(&mut EffectiveScope) -> Result<()>;
    // `members[1]` is folder 1 in the shuffled scope.
    let changes: [(&str, Change, &str); 5] = [
        (
            "source revision",
            |scope| {
                scope.members[1].source_revision = CatalogRevision::try_from(4_u64)?;
                Ok(())
            },
            "9010b797867f97c0d0b32ce2b079f3932881369650fafdd1031870b3ac88b942",
        ),
        (
            "policy epoch",
            |scope| {
                scope.members[1].policy_epoch = 3;
                Ok(())
            },
            "33ba46e7342a89c8eea50bc133192c6a0d0209a10ffe05066929759917037371",
        ),
        (
            "policy digest",
            |scope| {
                scope.members[1].policy_digest = Some("b".repeat(64).parse()?);
                Ok(())
            },
            "0404c793b8850b2ef3c219220eda2130c1866bee90105a258ccbc668359f5a6b",
        ),
        (
            "group revision",
            |scope| {
                let ResolvedBase::Selection { groups, .. } = &mut scope.base else {
                    anyhow::bail!("a mixed base");
                };
                groups[1].revision = CatalogRevision::try_from(5_u64)?;
                Ok(())
            },
            "d28c98b71269a3b256d4cf8f6d0a431f03cf60ac65e43bb620946c869fb1deb7",
        ),
        (
            "availability fence",
            |scope| {
                scope.availability_revision = Some(20);
                Ok(())
            },
            "fc1dcd7cc18d43217025071943122f9952336972f663b2125672c3d4d39a950e",
        ),
    ];
    for (name, change, expected) in changes {
        let mut scope = mixed_scope()?;
        change(&mut scope)?;
        let after = scope.canonical()?.digest()?;
        assert_eq!(after.to_string(), expected, "{name}");
        assert_eq!(
            resume(&token, &request, &state(&after)?, 64),
            Err(ContinuationRefused::Stale),
            "{name}"
        );
    }
    // A new connection resolves the same facts, so its scope is the same one
    // and the page token still holds.
    let again = mixed_scope()?.canonical()?.digest()?;
    assert_eq!(again, before);
    assert_eq!(resume(&token, &request, &state(&again)?, 64), Ok(8));
    Ok(())
}

#[test]
fn a_scope_with_the_wrong_audience_member_or_repeat_has_no_digest() -> Result<()> {
    let mut agent = one_scope()?;
    agent.availability_revision = Some(1);
    assert!(agent.canonical().is_err(), "the owner carries no fence");
    let mut repeated = one_scope()?;
    repeated.members.push(repeated.members[0].clone());
    assert!(repeated.canonical().is_err());
    let mut foreign = one_scope()?;
    foreign.members[0].include[0].at.index_id = index("2");
    assert!(foreign.canonical().is_err());
    let mut empty = one_scope()?;
    empty.members[0].include.clear();
    assert!(empty.canonical().is_err());
    // A folder base names exactly its own member.
    let mut other_folder = one_scope()?;
    other_folder.base = ResolvedBase::Folder {
        index_id: index("2"),
    };
    assert!(other_folder.canonical().is_err());
    let mut second_member = one_scope()?;
    let mut member = second_member.members[0].clone();
    member.index_id = index("2");
    member.include[0].at.index_id = index("2");
    member.exclude.clear();
    second_member.members.push(member);
    assert!(second_member.canonical().is_err());
    // A selection names a group once, whatever revision each copy carries.
    let twice: Result<EffectiveScope, _> = serde_json::from_value(json!({
        "audience": "owner",
        "base": {"kind": "selection", "folders": [], "groups": [
            {"group_id": group("7"), "revision": 2}, {"group_id": group("7"), "revision": 4}]},
        "availability_revision": null,
        "members": one_scope()?.members,
    }));
    assert!(twice?.canonical().is_err());
    Ok(())
}

#[test]
fn arms_intersect_only_inside_one_folder_and_root() {
    let arm = |at: Location, repository: Option<Location>| EffectiveArm { at, repository };
    let api = at("1", "3", "apps/api");
    let repository = arm(api.clone(), Some(api.clone()));
    let inside = arm(at("1", "3", "apps/api/src"), None);
    assert_eq!(
        repository.intersect(&inside),
        Some(arm(at("1", "3", "apps/api/src"), Some(api.clone())))
    );
    assert_eq!(
        arm(at("1", "3", "apps"), None).intersect(&repository),
        Some(repository.clone())
    );
    for other in [
        arm(at("1", "3", "apps/apiary"), None),
        arm(at("1", "4", "apps/api"), None),
        arm(at("2", "3", "apps/api"), None),
        arm(api, Some(at("1", "3", "apps"))),
    ] {
        assert_eq!(repository.intersect(&other), None, "{other:?}");
    }
}

/// The caller selector and the resolved identity never decode as each other.
#[test]
fn a_resolved_base_is_not_a_caller_selector() {
    let named = json!({"kind": "named", "name": "group:Payouts"});
    let workspace = |path: &str| json!({"kind": "workspace", "path": path});
    let folder = json!({"kind": "folder", "index_id": index("1")});
    let decodes = |value: &Value| serde_json::from_value::<EvidenceBase>(value.clone()).is_ok();
    assert!(decodes(&named));
    for path in [r"C:\Work", "/srv/work", r"\\server\share"] {
        assert!(decodes(&workspace(path)), "{path}");
    }
    for path in ["Work", "", r"C:Work", "./work"] {
        assert!(!decodes(&workspace(path)), "{path}");
    }
    assert!(!decodes(&folder));
    assert!(!decodes(&json!({"kind": "named", "name": "folder:"})));
    assert!(serde_json::from_value::<ResolvedBase>(named).is_err());
}

#[test]
fn a_token_is_checked_by_version_then_request_then_state_then_position() -> Result<()> {
    let (request, state) = (digest(0xab), digest(0xcd));
    let token = issue(&request, &state, 7)?;
    assert_eq!(resume(&token, &request, &state, 7), Ok(7));
    assert_eq!(
        resume(&token, &request, &state, 6),
        Err(ContinuationRefused::Invalid)
    );
    assert_eq!(
        resume(&token, &digest(1), &digest(1), 6),
        Err(ContinuationRefused::Mismatch)
    );
    assert_eq!(
        resume(&token, &request, &digest(1), 6),
        Err(ContinuationRefused::Stale)
    );
    let version = token.replacen("p_01", "p_02", 1);
    let zero = format!("{}00000000", &token[..token.len() - 8]);
    for damaged in [
        version.as_str(),
        zero.as_str(),
        &token[..token.len() - 1],
        &token[2..],
        &token.to_uppercase(),
        "",
    ] {
        assert_eq!(
            resume(damaged, &request, &state, 7),
            Err(ContinuationRefused::Invalid),
            "{damaged}"
        );
    }
    // A changed state comes before a position that no page issued.
    assert_eq!(
        resume(&zero, &request, &digest(1), 7),
        Err(ContinuationRefused::Stale)
    );
    assert!(issue(&request, &state, 0).is_err());
    Ok(())
}

/// The Work example: two repositories, a nested demo inside one of them, an
/// ordinary folder, a similarly named sibling and an additional root.
const PUBLISHED: [&str; 8] = [
    "README.md",
    "apps/payments-api/src/main.rs",
    "apps/payments-api/samples/demo/demo.rs",
    "apps/payments-api-old/src/main.rs",
    "apps/payments-ui/index.ts",
    "specs/Payments/current.md",
    "specs/Payments/Drafts/new.md",
    "@notes/2026/plan.md",
];

fn tree_roots() -> Vec<TreeRoot> {
    vec![
        TreeRoot {
            source_root_id: root("3"),
            aliases: vec![],
        },
        TreeRoot {
            source_root_id: root("4"),
            aliases: vec!["notes".into()],
        },
    ]
}
fn boundaries(repositories: &[&str], gaps: &[&str]) -> SourceBoundaries {
    let mut value = json!({
        "repositories": repositories.iter()
            .map(|path| json!({"path": path, "evidence": "git_directory"}))
            .collect::<Vec<_>>(),
    });
    if !gaps.is_empty() {
        value["gaps"] = gaps
            .iter()
            .map(|path| json!({"path": path, "reason": "marker_invalid"}))
            .collect();
    }
    serde_json::from_value(value).unwrap()
}
fn roster() -> BTreeMap<SourceRootId, SourceBoundaries> {
    BTreeMap::from([
        (
            root("3"),
            boundaries(
                &[
                    "apps/payments-api",
                    "apps/payments-api/samples/demo",
                    "apps/payments-ui",
                ],
                &[],
            ),
        ),
        (root("4"), boundaries(&[], &[])),
    ])
}
/// One folder's tree request, answered the way the service answers it.
#[derive(Clone)]
struct Tree {
    include: Vec<EffectiveArm>,
    exclude: Vec<Location>,
    parent: Option<Location>,
    depth: u32,
    repositories_only: bool,
    limit: u32,
    max_bytes: u64,
    name: String,
    scope: Sha256Digest,
    request: Sha256Digest,
    continuation: Option<String>,
}
impl Tree {
    /// Every location here is one that the caller typed.
    fn part(&self, share: TreeShare) -> LocationTreeMember {
        LocationTreeMember {
            index_id: index("1"),
            roots: tree_roots(),
            include: self.include.clone(),
            exclude: self.exclude.clone(),
            required: self
                .include
                .iter()
                .map(|arm| &arm.at)
                .chain(&self.exclude)
                .cloned()
                .collect(),
            repositories: self
                .include
                .iter()
                .filter_map(|arm| arm.repository.clone())
                .collect(),
            parent: self.parent.clone(),
            depth: self.depth,
            repositories_only: self.repositories_only,
            position: share.position,
            limit: share.limit,
            max_bytes: self.max_bytes,
            directories: share.directories,
            gaps: share.gaps,
        }
    }
    fn answer(
        &self,
        part: impl FnOnce(&LocationTreeMember) -> Result<LocationTreeMemberReply>,
    ) -> Result<LocationTreeReply> {
        let selection = LocationSet {
            include: self
                .include
                .iter()
                .map(|arm| LocationArm {
                    mode: if arm.repository.is_some() {
                        LocationMode::Repository
                    } else {
                        LocationMode::Subtree
                    },
                    at: arm.at.clone(),
                })
                .collect(),
            exclude: self.exclude.clone(),
        };
        let label = format!("folder:{}", self.name);
        let read = TreeRead {
            label: &label,
            selection: &selection,
            scope: self.scope,
            proved: &[],
            unproved: &[],
            located: false,
            undecided: false,
            mixed: false,
            request: self.request,
            continuation: self.continuation.as_deref(),
            limit: self.limit,
            max_bytes: self.max_bytes,
        };
        let member = self.part(TreeCursor::new(read.position()?, self.limit).next());
        read.reply(vec![TreeAnswer {
            index_id: index("1"),
            name: self.name.clone(),
            reply: Some(part(&member)?),
            unavailable: None,
        }])
    }
}
fn member(include: Vec<EffectiveArm>) -> Tree {
    Tree {
        include,
        exclude: vec![],
        parent: None,
        depth: 1,
        repositories_only: false,
        limit: 100,
        max_bytes: 262_144,
        name: "Work".into(),
        scope: digest(0x11),
        request: digest(0x22),
        continuation: None,
    }
}
fn arm(source: &str, path: &str, repository: bool) -> EffectiveArm {
    let at = at("1", source, path);
    EffectiveArm {
        repository: repository.then(|| at.clone()),
        at,
    }
}
fn whole() -> Vec<EffectiveArm> {
    vec![arm("3", "", false), arm("4", "", false)]
}
fn page_at(
    member: &Tree,
    roster: &BTreeMap<SourceRootId, SourceBoundaries>,
    revision: &str,
) -> Result<LocationTreeReply> {
    page_of(member, roster, revision, &PUBLISHED, true)
}
fn page_of(
    member: &Tree,
    roster: &BTreeMap<SourceRootId, SourceBoundaries>,
    revision: &str,
    published: &[&str],
    complete: bool,
) -> Result<LocationTreeReply> {
    member.answer(|part| {
        let mut tree = TreeBuilder::new(part, roster)?;
        for path in published {
            tree.push(path)?;
        }
        tree.finish(revision.parse::<RevisionToken>()?, complete)
    })
}
fn page(
    member: &Tree,
    roster: &BTreeMap<SourceRootId, SourceBoundaries>,
) -> Result<LocationTreeReply> {
    page_at(member, roster, REVISION)
}
fn refusal(result: Result<LocationTreeReply>) -> TreeRefused {
    result.unwrap_err().downcast::<TreeRefused>().unwrap()
}
fn refused(member: &Tree) -> TreeRefused {
    refusal(page(member, &roster()))
}
fn paths(page: &LocationTreeReply) -> Vec<&str> {
    page.rows.iter().map(|row| row.path.as_str()).collect()
}

#[test]
fn the_tree_shows_roots_directories_and_repositories_with_a_pasteable_path() -> Result<()> {
    let shown = page(&member(whole()), &roster())?;
    let rows: Vec<_> = shown
        .rows
        .iter()
        .map(|row| (row.path.as_str(), row.kind, row.level, row.children))
        .collect();
    assert_eq!(
        rows,
        [
            (".", LocationKind::Root, 0, true),
            ("apps", LocationKind::Directory, 1, true),
            ("specs", LocationKind::Directory, 1, true),
            ("@notes", LocationKind::Root, 0, true),
            ("@notes/2026", LocationKind::Directory, 1, false),
        ]
    );
    assert_eq!(shown.total, ResultTotal::Exact { count: 5 });
    assert!(shown.status.coverage_gaps.is_empty() && shown.continuation.is_none());
    // Pasted back, each spelling names the location of its row.
    let roots = tree_roots();
    for row in &shown.rows {
        let (root, path) = split(&roots, &row.path).context("an indexed spelling")?;
        assert_eq!(at_root(root.source_root_id, path), row.at, "{}", row.path);
    }

    let mut below = member(whole());
    below.parent = Some(at("1", "3", "apps"));
    let shown = page(&below, &roster())?;
    assert_eq!(
        shown
            .rows
            .iter()
            .map(|row| (row.path.as_str(), row.kind, row.level))
            .collect::<Vec<_>>(),
        [
            ("apps/payments-api", LocationKind::Repository, 1),
            ("apps/payments-api-old", LocationKind::Directory, 1),
            ("apps/payments-ui", LocationKind::Repository, 1),
        ]
    );
    Ok(())
}

#[test]
fn repositories_are_listed_at_any_depth_and_an_arm_stops_at_a_nested_one() -> Result<()> {
    let mut only = member(whole());
    only.repositories_only = true;
    assert_eq!(
        paths(&page(&only, &roster())?),
        [
            "apps/payments-api",
            "apps/payments-api/samples/demo",
            "apps/payments-ui"
        ]
    );
    let mut repository = member(vec![arm("3", "apps/payments-api", true)]);
    repository.depth = 4;
    assert_eq!(
        paths(&page(&repository, &roster())?),
        ["apps/payments-api", "apps/payments-api/src"]
    );
    let mut subtree = member(vec![arm("3", "apps/payments-api", false)]);
    subtree.depth = 4;
    assert_eq!(
        paths(&page(&subtree, &roster())?),
        [
            "apps/payments-api",
            "apps/payments-api/samples",
            "apps/payments-api/samples/demo",
            "apps/payments-api/src"
        ]
    );
    Ok(())
}

#[test]
fn an_exclusion_and_a_narrow_base_hide_everything_else() -> Result<()> {
    let mut narrowed = member(vec![arm("3", "specs", false)]);
    narrowed.exclude = vec![at("1", "3", "specs/Payments/Drafts")];
    narrowed.depth = 8;
    let shown = page(&narrowed, &roster())?;
    assert_eq!(paths(&shown), ["specs", "specs/Payments"]);
    assert!(
        !shown.rows[1].children,
        "the excluded child is not hinted at"
    );
    Ok(())
}

#[test]
fn the_tree_refuses_what_it_cannot_settle() {
    assert_eq!(
        refused(&member(vec![arm("3", "aps", false)])),
        TreeRefused::LocationNotFound
    );
    assert_eq!(
        refused(&member(vec![arm("3", "specs", true)])),
        TreeRefused::RepositoryNotFound
    );
    let mut unexamined = roster();
    unexamined.remove(&root("3"));
    let uncertain = BTreeMap::from([(root("3"), boundaries(&["apps/payments-api"], &["apps"]))]);
    for roster in [unexamined, uncertain] {
        assert_eq!(
            refusal(page(
                &member(vec![arm("3", "apps/payments-api", true)]),
                &roster
            )),
            TreeRefused::RepositoryUnresolved
        );
    }
    // A mistyped exclusion would show what the caller meant to hide.
    let mut mistyped = member(whole());
    mistyped.exclude = vec![at("1", "3", "specs/Payments/Draft")];
    assert_eq!(refused(&mistyped), TreeRefused::LocationNotFound);
    let mut nothing = member(vec![arm("3", "specs/Payments/Drafts", false)]);
    nothing.exclude = vec![at("1", "3", "specs")];
    assert_eq!(refused(&nothing), TreeRefused::SelectionEmpty);
    let mut outside = member(vec![arm("3", "specs", false)]);
    outside.parent = Some(at("1", "3", "apps"));
    assert_eq!(refused(&outside), TreeRefused::LocationNotFound);
}

#[test]
fn an_unexamined_root_is_reported_instead_of_called_a_plain_directory() -> Result<()> {
    let shown = page(&member(whole()), &BTreeMap::new())?;
    assert!(
        shown
            .rows
            .iter()
            .all(|row| row.coverage == RowCoverage::RepositoryUncertain)
    );
    assert_eq!(
        shown.status.coverage_gaps,
        [
            CoverageGap::RepositoryUncertain {
                at: at("1", "3", "")
            },
            CoverageGap::RepositoryUncertain {
                at: at("1", "4", "")
            },
        ]
    );
    Ok(())
}

/// Coverage describes only what the page may show.
#[test]
fn a_gap_outside_the_shown_view_is_not_reported() -> Result<()> {
    // A gap in a sibling of the parent.
    let sibling = BTreeMap::from([(
        root("3"),
        boundaries(&["apps/payments-api"], &["apps/payments-ui"]),
    )]);
    let mut below = member(vec![arm("3", "apps", false)]);
    below.parent = Some(at("1", "3", "apps/payments-api"));
    let shown = page(&below, &sibling)?;
    assert!(
        shown.status.coverage_gaps.is_empty(),
        "{:?}",
        shown.status.coverage_gaps
    );
    assert!(
        shown
            .rows
            .iter()
            .all(|row| row.coverage == RowCoverage::Complete)
    );
    // A gap inside an exclusion changes nothing above it.
    let excluded = BTreeMap::from([(root("3"), boundaries(&[], &["specs/Payments/Drafts"]))]);
    let mut narrowed = member(vec![arm("3", "specs", false)]);
    narrowed.exclude = vec![at("1", "3", "specs/Payments/Drafts")];
    narrowed.depth = 8;
    let shown = page(&narrowed, &excluded)?;
    assert!(
        shown.status.coverage_gaps.is_empty(),
        "{:?}",
        shown.status.coverage_gaps
    );
    assert!(
        shown
            .rows
            .iter()
            .all(|row| row.coverage == RowCoverage::Complete)
    );
    // A gap above the shown location is reported at that location.
    let above = BTreeMap::from([(root("3"), boundaries(&[], &["apps"]))]);
    let shown = page(&member(vec![arm("3", "apps/payments-ui", false)]), &above)?;
    assert_eq!(
        shown.status.coverage_gaps,
        [CoverageGap::RepositoryUncertain {
            at: at("1", "3", "apps/payments-ui")
        }]
    );
    Ok(())
}

/// The whole reply, with the longest folder name, fits the byte limit. Named
/// gaps use at most a quarter of it, and one size gap stands for the rest. It
/// stands for all of them where they would leave no room for a row.
#[test]
fn a_large_coverage_list_under_a_small_byte_limit_still_fits() -> Result<()> {
    let long = "a".repeat(150);
    let gaps: Vec<String> = (0..200).map(|n| format!("specs/x{n:03}/{long}")).collect();
    let gaps: Vec<&str> = gaps.iter().map(String::as_str).collect();
    let crowded = BTreeMap::from([
        (root("3"), boundaries(&[], &gaps)),
        (root("4"), boundaries(&[], &[])),
    ]);
    let mut request = member(whole());
    request.max_bytes = 16 * 1024;
    request.name = "\"".repeat(256);
    let shown = page(&request, &crowded)?;
    assert!(!shown.rows.is_empty());
    assert!(
        shown
            .status
            .coverage_gaps
            .contains(&CoverageGap::SizeBudget {})
    );
    let named = |reply: &LocationTreeReply| -> Vec<CoverageGap> {
        reply
            .status
            .coverage_gaps
            .iter()
            .filter(|gap| matches!(gap, CoverageGap::RepositoryUncertain { .. }))
            .cloned()
            .collect()
    };
    let bytes = serde_json::to_vec(&named(&shown))?.len();
    assert!((3 * 1024..=4 * 1024 + 2).contains(&bytes), "{bytes} bytes");
    assert!(serde_json::to_vec(&shown)?.len() <= 16 * 1024);

    // The echoed exclusions leave no room for both the named gaps and a row.
    let branch = "e".repeat(2_600);
    let excluded: Vec<String> = (1..=4).map(|n| format!("x{n}/{branch}")).collect();
    let files: Vec<String> = excluded.iter().map(|path| format!("{path}/f.md")).collect();
    let mut published = PUBLISHED.to_vec();
    published.extend(files.iter().map(String::as_str));
    request.exclude = excluded.iter().map(|path| at("1", "3", path)).collect();
    let shown = page_of(&request, &crowded, REVISION, &published, true)?;
    assert!(!shown.rows.is_empty());
    assert_eq!(named(&shown), []);
    assert_eq!(shown.status.coverage_gaps, [CoverageGap::SizeBudget {}]);
    assert!(serde_json::to_vec(&shown)?.len() <= 16 * 1024);
    Ok(())
}

#[test]
fn pages_join_without_a_gap_or_repeat_and_a_wrong_token_is_refused() -> Result<()> {
    let mut request = member(whole());
    request.depth = 8;
    let expected = [
        ".",
        "apps",
        "apps/payments-api",
        "apps/payments-api/samples",
        "apps/payments-api/samples/demo",
        "apps/payments-api/src",
        "apps/payments-api-old",
        "apps/payments-api-old/src",
        "apps/payments-ui",
        "specs",
        "specs/Payments",
        "specs/Payments/Drafts",
        "@notes",
        "@notes/2026",
    ];
    assert_eq!(paths(&page(&request, &roster())?), expected);
    request.limit = 5;
    let mut joined = Vec::new();
    let mut sizes = Vec::new();
    loop {
        let shown = page(&request, &roster())?;
        assert_eq!(shown.total, ResultTotal::Exact { count: 14 });
        sizes.push(shown.rows.len());
        joined.extend(shown.rows.into_iter().map(|row| row.path));
        let Some(next) = shown.continuation else {
            break;
        };
        request.continuation = Some(next);
    }
    assert_eq!(sizes, [5, 5, 4]);
    assert_eq!(joined, expected);

    let mut foreign = request.clone();
    foreign.request = digest(0x33);
    assert_eq!(refused(&foreign), TreeRefused::ContinuationMismatch);
    let mut rescoped = request.clone();
    rescoped.scope = digest(0x33);
    assert_eq!(refused(&rescoped), TreeRefused::StaleContinuation);
    let next = REVISION.replace(":7:", ":8:");
    assert_eq!(
        refusal(page_at(&request, &roster(), &next)),
        TreeRefused::StaleContinuation
    );
    // A position past the last page.
    let token = request.continuation.clone().context("a last token")?;
    request.continuation = Some(format!("{}0000000e", &token[..token.len() - 8]));
    assert_eq!(refused(&request), TreeRefused::ContinuationInvalid);
    Ok(())
}

/// A resumed request learns that its token is stale before it learns what the
/// new publication lacks.
#[test]
fn a_token_is_judged_before_the_rows_of_the_current_publication() -> Result<()> {
    let mut request = member(vec![arm("3", "specs", false)]);
    request.depth = 8;
    request.limit = 1;
    request.continuation = page(&request, &roster())?.continuation;
    assert!(request.continuation.is_some());
    let next = REVISION.replace(":7:", ":8:");
    let without_specs: Vec<_> = PUBLISHED
        .into_iter()
        .filter(|path| !path.starts_with("specs/"))
        .collect();
    assert_eq!(
        refusal(page_of(&request, &roster(), &next, &without_specs, true)),
        TreeRefused::StaleContinuation
    );
    // The same request without a token learns what is missing.
    request.continuation = None;
    assert_eq!(
        refusal(page_of(&request, &roster(), &next, &without_specs, true)),
        TreeRefused::LocationNotFound
    );

    // A damaged token is reported before a repository that the roster does
    // not settle.
    let mut unresolved = member(vec![arm("3", "apps/payments-api", true)]);
    assert_eq!(
        refusal(page(&unresolved, &BTreeMap::new())),
        TreeRefused::RepositoryUnresolved
    );
    unresolved.continuation = Some("p_zz".into());
    assert_eq!(
        refusal(page(&unresolved, &BTreeMap::new())),
        TreeRefused::ContinuationInvalid
    );
    Ok(())
}

/// A read that stopped early has no proved order, so a token resumes into
/// nothing rather than an unchecked position of a partial list.
#[test]
fn a_resumed_read_that_ran_out_of_time_shows_no_rows() -> Result<()> {
    let mut request = member(whole());
    request.depth = 8;
    request.limit = 2;
    request.continuation = page(&request, &roster())?.continuation;
    let shown = page_of(&request, &roster(), REVISION, &PUBLISHED[..3], false)?;
    assert!(shown.rows.is_empty() && shown.continuation.is_none());
    assert_eq!(shown.total, ResultTotal::AtLeast { count: 6 });
    Ok(())
}

#[test]
fn a_read_that_ran_out_of_time_gives_no_exact_total_and_no_token() -> Result<()> {
    let mut request = member(whole());
    request.limit = 1;
    let roster = roster();
    let shown = page_of(&request, &roster, REVISION, &PUBLISHED[..2], false)?;
    assert_eq!(shown.total, ResultTotal::AtLeast { count: 2 });
    assert_eq!(shown.status.coverage_gaps, [CoverageGap::TimeBudget {}]);
    assert!(shown.continuation.is_none());
    Ok(())
}

#[test]
fn limits_and_the_request_shape_are_closed() {
    let limits = |value: Value| -> Result<ReadLimits, TreeRefused> {
        serde_json::from_value::<RequestedLimits>(value)
            .unwrap()
            .settle()
    };
    assert_eq!(
        limits(json!({})),
        Ok(ReadLimits {
            time_ms: 120_000,
            max_bytes: 262_144
        })
    );
    for refused in [
        json!({"time_ms": 0}),
        json!({"time_ms": 120_001}),
        json!({"max_bytes": 1_048_577}),
        json!({"max_bytes": 100}),
    ] {
        assert_eq!(limits(refused), Err(TreeRefused::Limits));
    }
    for input in [
        json!({"depth": 0}),
        json!({"depth": 17}),
        json!({"limit": 0}),
        json!({"limit": 501}),
        json!({"files": true}),
    ] {
        assert!(serde_json::from_value::<LocationTreeInput>(input).is_err());
    }
    assert_eq!(TREE_VERSION, "airk.location-tree/1");
}

/// A resumed page whose first row does not fit beside the rest of the reply
/// moves nothing, so it issues no token and cannot be asked for again.
#[test]
fn a_resumed_page_without_room_for_a_row_is_partial_and_has_no_token() -> Result<()> {
    let long = "l".repeat(3000);
    let excluded: Vec<String> = (1..=4).map(|n| format!("x{n}/{long}")).collect();
    let mut published = vec![format!("a/{long}/f.md")];
    published.extend(excluded.iter().map(|path| format!("{path}/f.md")));
    let published: Vec<&str> = published.iter().map(String::as_str).collect();
    let mut request = member(vec![arm("3", "", false)]);
    request.exclude = excluded.iter().map(|path| at("1", "3", path)).collect();
    request.depth = 8;
    request.limit = 2;
    request.max_bytes = 16 * 1024;
    request.name = "\"".repeat(256);
    let first = page_of(&request, &roster(), REVISION, &published, true)?;
    assert_eq!(paths(&first), [".", "a"]);
    request.continuation = first.continuation;
    assert!(request.continuation.is_some());

    // The third row repeats its 3002-byte path in `path` and `at`, and the
    // four echoed exclusions leave less room than that.
    let resumed = page_of(&request, &roster(), REVISION, &published, true)?;
    assert!(resumed.rows.is_empty());
    assert_eq!(resumed.continuation, None);
    assert_eq!(resumed.status.coverage_gaps, [CoverageGap::SizeBudget {}]);
    // The rows that do not fit are known, and nothing continues to them.
    assert_eq!(resumed.total, ResultTotal::AtLeast { count: 3 });
    assert!(serde_json::to_vec(&resumed)?.len() <= 16 * 1024);
    Ok(())
}

/// Gaps give way to rows: named gaps that leave no room for a row become one
/// size gap, so a resumed page always advances. Every count of gaps from none
/// to more than the limit holds, including those that leave the envelope room
/// but not a row.
#[test]
fn named_gaps_give_way_to_a_row_on_a_resumed_page() -> Result<()> {
    let long = "g".repeat(120);
    let mut request = member(whole());
    request.depth = 8;
    request.limit = 1;
    request.max_bytes = 16 * 1024;
    request.name = "\"".repeat(256);
    for count in 0..=80 {
        let gaps: Vec<String> = (0..count)
            .map(|n| format!("specs/g{n:03}/{long}"))
            .collect();
        let gaps: Vec<&str> = gaps.iter().map(String::as_str).collect();
        let crowded = BTreeMap::from([
            (root("3"), boundaries(&[], &gaps)),
            (root("4"), boundaries(&[], &[])),
        ]);
        request.continuation = None;
        let first = page(&request, &crowded)?;
        assert_eq!(first.rows.len(), 1, "{count}");
        request.continuation = first.continuation;
        assert!(request.continuation.is_some(), "{count}");
        let resumed = page(&request, &crowded)?;
        assert_eq!(resumed.rows.len(), 1, "{count}");
        assert!(resumed.continuation.is_some(), "{count}");
        assert!(serde_json::to_vec(&resumed)?.len() <= 16 * 1024, "{count}");
    }
    Ok(())
}

/// A repository arm stops at a nested repository, so a gap inside the nested
/// one is outside the arm and is not named. A subtree arm names both.
#[test]
fn a_gap_inside_a_nested_repository_is_outside_a_repository_arm() -> Result<()> {
    let gapped = BTreeMap::from([(
        root("3"),
        boundaries(
            &["apps/payments-api", "apps/payments-api/samples/demo"],
            &[
                "apps/payments-api/samples/demo/vendor",
                "apps/payments-api/src/generated",
            ],
        ),
    )]);
    let uncertain = |path: &str| CoverageGap::RepositoryUncertain {
        at: at("1", "3", path),
    };
    let mut repository = member(vec![arm("3", "apps/payments-api", true)]);
    repository.depth = 4;
    let shown = page(&repository, &gapped)?;
    assert_eq!(
        shown.status.coverage_gaps,
        [uncertain("apps/payments-api/src/generated")]
    );
    let text = serde_json::to_string(&shown)?;
    assert!(!text.contains("vendor"), "{text}");

    let mut subtree = member(vec![arm("3", "apps/payments-api", false)]);
    subtree.depth = 4;
    assert_eq!(
        page(&subtree, &gapped)?.status.coverage_gaps,
        [
            uncertain("apps/payments-api/samples/demo/vendor"),
            uncertain("apps/payments-api/src/generated"),
        ]
    );
    Ok(())
}

/// A gap whose directory the permanent read policy withholds is never named.
/// The page reports one anonymous restricted gap instead.
#[test]
fn a_gap_that_the_read_policy_withholds_becomes_one_anonymous_gap() -> Result<()> {
    let gapped = BTreeMap::from([
        (
            root("3"),
            boundaries(
                &["apps/payments-api"],
                &["apps/payments-ui/build", "specs/Payments/Drafts"],
            ),
        ),
        (root("4"), boundaries(&[], &[])),
    ]);
    // The policy keeps `specs` out of the index, so none of its files is
    // published either.
    let published: Vec<&str> = PUBLISHED
        .into_iter()
        .filter(|path| !path.starts_with("specs"))
        .collect();
    let mut request = member(whole());
    request.depth = 8;
    let shown = request.answer(|part| {
        let mut tree = TreeBuilder::new(part, &gapped)?
            .show_gaps_where(|directory| directory != "specs" && !directory.starts_with("specs/"));
        for path in &published {
            tree.push(path)?;
        }
        tree.finish(REVISION.parse()?, true)
    })?;
    assert_eq!(
        shown.status.coverage_gaps,
        [
            CoverageGap::RepositoryUncertain {
                at: at("1", "3", "apps/payments-ui/build")
            },
            CoverageGap::Restricted {},
        ]
    );
    let text = serde_json::to_string(&shown)?;
    assert!(!text.contains("specs"), "{text}");
    Ok(())
}

/// A folder without a current publication is judged by the token first: a
/// resumed request is stale and a damaged token is invalid. Only a first page
/// learns that nothing was read there, and it says why: that is not the same as
/// a folder that holds nothing.
#[test]
fn a_lost_publication_answers_a_resumed_request_with_its_token() -> Result<()> {
    let mut request = member(whole());
    request.limit = 1;
    let unpublished =
        |request: &Tree| refusal(request.answer(|_| Ok(LocationTreeMemberReply::Unpublished)));
    let first = request.answer(|_| Ok(LocationTreeMemberReply::Unpublished))?;
    assert!(first.rows.is_empty() && first.continuation.is_none());
    assert_eq!(first.total, ResultTotal::AtLeast { count: 0 });
    assert_eq!(first.status.coverage, CoverageState::Partial);
    assert!(matches!(
        first.status.coverage_gaps[..],
        [CoverageGap::MemberUnavailable { index_id, .. }] if index_id == index("1")
    ));
    request.continuation = page(&request, &roster())?.continuation;
    assert!(request.continuation.is_some());
    assert_eq!(unpublished(&request), TreeRefused::StaleContinuation);
    request.continuation = Some("p_zz".into());
    assert_eq!(unpublished(&request), TreeRefused::ContinuationInvalid);
    request.continuation = Some(issue(&digest(0x33), &digest(0x44), 1)?);
    assert_eq!(unpublished(&request), TreeRefused::ContinuationMismatch);
    Ok(())
}

/// Agent availability treats `build` and `Build` as possibly one directory and
/// withholds both. The owner's tree compares names exactly: with the same
/// exclusion it hides only `build` and still shows `Build`.
#[test]
fn the_over_denial_of_other_spellings_is_for_agents_only() -> Result<()> {
    use airk_core::agent_availability::{AvailabilitySnapshot, FolderPolicy};
    use std::collections::BTreeSet;
    let agents = AvailabilitySnapshot::project(
        1,
        &[FolderPolicy {
            index_id: index("1"),
            roots: BTreeSet::from([root("3")]),
            available: true,
            exclusions: vec![at("1", "3", "build")],
        }],
        &[],
        &BTreeSet::new(),
    );
    for path in ["build/b.md", "Build/a.md", "BUILD/c.md"] {
        assert!(!agents.permits(&at("1", "3", path)), "{path}");
    }
    assert!(agents.permits(&at("1", "3", "src/c.md")));

    let mut owner = member(vec![arm("3", "", false)]);
    owner.exclude = vec![at("1", "3", "build")];
    let shown = page_of(
        &owner,
        &roster(),
        REVISION,
        &["Build/a.md", "build/b.md", "src/c.md"],
        true,
    )?;
    assert_eq!(paths(&shown), [".", "Build", "src"]);
    Ok(())
}

#[test]
fn owner_tree_pages_at_16_kib_with_many_unexamined_roots() -> Result<()> {
    use airk_core::identity::Incarnation;
    use std::collections::BTreeSet;

    let mut request = member(vec![arm("3", "", false)]);
    request.limit = 1;
    request.max_bytes = 16 * 1024;
    let mut roots = vec![TreeRoot {
        source_root_id: root("3"),
        aliases: vec![],
    }];
    for number in 1..=16 {
        let id = SourceRootId::from_identity(Incarnation::from_bytes([number; 16]));
        roots.push(TreeRoot {
            source_root_id: id,
            aliases: vec![format!("unexamined-{number:03}")],
        });
        request.include.push(EffectiveArm {
            at: at_root(id, ""),
            repository: None,
        });
    }

    let markers = (0..64)
        .map(|n| format!("unused/marker-{n:02}-{}", "x".repeat(64)))
        .collect::<Vec<_>>();
    let gaps = markers.iter().map(String::as_str).collect::<Vec<_>>();
    let roster = BTreeMap::from([(root("3"), boundaries(&[], &gaps))]);
    let mut tokens = BTreeSet::new();
    for expected in [".", "alpha", "bravo", "charlie"] {
        let reply = request.answer(|part| {
            let mut part = part.clone();
            part.roots.clone_from(&roots);
            // These roots came from the owner's whole-folder base. Unlike
            // explicitly typed locations, no caller requires them to resolve.
            part.required.clear();
            let mut tree = TreeBuilder::new(&part, &roster)?;
            for path in ["alpha/a.md", "bravo/b.md", "charlie/c.md"] {
                tree.push(path)?;
            }
            tree.finish(REVISION.parse()?, true)
        })?;
        assert_eq!(paths(&reply), [expected]);
        assert!(serde_json::to_vec(&reply)?.len() <= 16 * 1024);
        assert!(
            reply
                .status
                .coverage_gaps
                .contains(&CoverageGap::SizeBudget {})
        );
        assert!(
            reply
                .status
                .coverage_gaps
                .iter()
                .any(|gap| matches!(gap, CoverageGap::RepositoryUncertain { .. }))
        );
        if expected == "charlie" {
            assert_eq!(reply.continuation, None);
        } else {
            let token = reply
                .continuation
                .context("required continuation missing")?;
            assert!(tokens.insert(token.clone()), "a page repeated its token");
            request.continuation = Some(token);
        }
    }
    Ok(())
}

#[test]
fn t07_second_tree_member_reaches_the_directory_bound_on_initial_and_resumed_pages() -> Result<()> {
    const TREE_DIRECTORY_LIMIT: u32 = 262_144;
    let fixture = member(vec![arm("3", "", false)]);
    let selection = LocationSet {
        include: vec![],
        exclude: vec![],
    };
    let first_index = index("1");
    let second_index = index("2");
    let revision: RevisionToken = REVISION.parse()?;
    let published = [first_index, second_index].map(|index_id| MemberPublication {
        index_id,
        revision: Some(revision),
    });
    let state = state_digest(&fixture.scope, &published, &[TREE_VERSION])?;
    let token = issue(&fixture.request, &state, 2)?;
    let roster = roster();
    for continuation in [None, Some(token.as_str())] {
        let read = TreeRead {
            label: "group:two",
            selection: &selection,
            scope: fixture.scope,
            proved: &[],
            unproved: &[],
            located: false,
            undecided: false,
            mixed: false,
            request: fixture.request,
            continuation,
            limit: 4,
            max_bytes: 262_144,
        };
        let mut cursor = TreeCursor::new(read.position()?, read.limit);
        assert_eq!(cursor.next().directories, TREE_DIRECTORY_LIMIT);
        let first = fixture.part(cursor.next());
        let mut builder = TreeBuilder::new(&first, &roster)?;
        builder.push("head/readme.md")?;
        let first = builder.finish(revision, true)?;
        let LocationTreeMemberReply::Page(page) = &first else {
            anyhow::bail!("first folder refused: {first:?}");
        };
        assert_eq!(page.total, ResultTotal::Exact { count: 2 });
        cursor.take(page);
        let share = cursor.next();
        assert_eq!(share.directories, TREE_DIRECTORY_LIMIT - 2);
        assert_eq!(share.position, 0);

        let mut second = fixture.part(share);
        second.index_id = second_index;
        for arm in &mut second.include {
            arm.at.index_id = second_index;
        }
        for at in &mut second.required {
            at.index_id = second_index;
        }
        let mut builder = TreeBuilder::new(&second, &roster)?;
        for n in 0..share.directories {
            builder.push(&format!("dir{n:06}/readme.md"))?;
        }
        assert!(builder.full(), "the second folder crossed the shared bound");
        let second = builder.finish(revision, true)?;
        let reply = read.reply(vec![
            TreeAnswer {
                index_id: first_index,
                name: "First".into(),
                reply: Some(first),
                unavailable: None,
            },
            TreeAnswer {
                index_id: second_index,
                name: "Second".into(),
                reply: Some(second),
                unavailable: None,
            },
        ])?;
        assert_eq!(
            reply.total,
            ResultTotal::AtLeast {
                count: u64::from(TREE_DIRECTORY_LIMIT)
            }
        );
        assert_eq!(reply.status.coverage_gaps, [CoverageGap::SizeBudget {}]);
        assert_eq!(reply.continuation, None);
        if continuation.is_some() {
            assert!(
                reply.rows.is_empty(),
                "resumed page emitted rows despite the cut"
            );
        } else {
            assert_eq!(paths(&reply), [".", "head", ".", "dir000000"]);
        }
    }
    Ok(())
}

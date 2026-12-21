// SPDX-License-Identifier: Apache-2.0
//! Saved groups, root witnesses and agent availability against hand-written
//! expectations. Every digest below came from a script that shares no code with
//! AIRK and framed the literal bytes itself.
use airk_core::{
    agent_availability::{
        AgentAvailability, AvailabilitySnapshot, DenialCause, FolderPolicy, RootOverlap,
    },
    group_rules::{
        GroupFormUnavailable, GroupMember, GroupReviewRequired, GroupRule, GroupRuleDraft,
        GroupRulesRefused, GroupSummary, RootObservation, RootWitness, RuleId, RuleMode,
        RuleReviewReason, review, reviewed_rules, validate_drafts,
    },
    identity::Sha256Digest,
    index_catalog::{CatalogRevision, IndexId, QueryProject, QueryProjectId, SourceRootId},
    location_selection::Location,
    repository_boundaries::{BoundaryLimit, SourceBoundaries},
};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn index(digit: &str) -> IndexId {
    format!("idx_{}", digit.repeat(32)).parse().unwrap()
}
fn root(digit: &str) -> SourceRootId {
    format!("src_{}", digit.repeat(32)).parse().unwrap()
}
fn group(digit: &str) -> QueryProjectId {
    format!("prj_{}", digit.repeat(32)).parse().unwrap()
}
fn at(folder: &str, source: &str, path: &str) -> Location {
    Location {
        index_id: index(folder),
        source_root_id: root(source),
        path: path.into(),
    }
}
fn digest(byte: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([byte; 32])
}
fn draft(mode: RuleMode, at: Location) -> GroupRuleDraft {
    GroupRuleDraft { at, mode }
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
fn present(witness: u8, roster: Option<SourceBoundaries>) -> RootObservation {
    RootObservation::Present {
        witness: RootWitness(digest(witness)),
        boundaries: roster,
    }
}

/// The canonical bytes are written out here: the path and its length, the
/// volume, the file ID, and one byte that says whether a creation time follows.
#[test]
fn the_root_witness_binds_every_field_and_a_missing_creation_time() {
    let bytes = |path: &str, volume: u64, file: u128, created: Option<i64>| {
        let mut bytes = (path.len() as u64).to_be_bytes().to_vec();
        bytes.extend(path.as_bytes());
        bytes.extend(volume.to_be_bytes());
        bytes.extend(file.to_be_bytes());
        match created {
            Some(time) => {
                bytes.push(1);
                bytes.extend(time.to_be_bytes());
            }
            None => bytes.push(0),
        }
        bytes
    };
    for (identity, expected) in [
        (
            bytes(
                r"C:\Work\Überblick",
                0x1122_3344_5566_7788,
                0x0001_0203_0405_0607_0809_0a0b_0c0d_0e0f,
                Some(1_700_000_000_123_456_700),
            ),
            "3da9022c384315c1bd23efd0b61bd9d9af69177bdc778be60702e3ce7936ea6c",
        ),
        (
            bytes("/srv/work", 2049, 131_074, None),
            "7f2a42319103102b4dd9c2f679caa4269ce558d1866655948221e931eccf4a10",
        ),
        (
            bytes("/srv/work", 2049, 131_074, Some(0)),
            "940fd0db8120e160cd15be33b29457b1b7ba82c8edddef8460060081d48bedfa",
        ),
        (
            bytes("/srv/work", 2049, 131_074, Some(-1)),
            "a552a7535a86f0ca61c003dd81008611832e7465bcdb41bc34bad832d180abd0",
        ),
    ] {
        assert_eq!(RootWitness::of(&identity).to_string(), expected);
    }
}

#[test]
fn rule_identities_follow_from_the_owner_the_position_and_the_mode() {
    assert_eq!(
        RuleId::group(group("7"), &at("1", "3", "apps"), RuleMode::Subtree).to_string(),
        "rule_5cd9b5349637163caef735673a66bb41"
    );
    assert_eq!(
        RuleId::agent_exclusion(&at("1", "3", "specs/drafts")).to_string(),
        "rule_64d7950fbc2b8adbcbc9fa3e8794cd2f"
    );
}

/// The review table of the contract, one line for each rule kind and finding.
#[test]
fn each_rule_kind_reports_what_the_contract_names() {
    use RuleMode::{Exclude, Repository, Subtree};
    use RuleReviewReason::{
        BoundaryLost, BoundaryUncertain, FolderRemoved, LocationMissing, RootReplaced,
    };
    let reviewed = Some(RootWitness(digest(1)));
    let roster = || {
        Some(boundaries(
            &["apps/api", "apps/ui"],
            &["apps/ui/x", "vendor"],
        ))
    };
    let same = present(1, roster());
    let other = present(2, roster());
    let unproven = RootObservation::Unproven;
    let removed = RootObservation::Removed;
    let unexamined = present(1, None);
    let mut cut = boundaries(&["apps/api"], &[]);
    cut.unlocalized = Some(BoundaryLimit::Bytes);
    let cut = present(1, Some(cut));
    for (mode, path, observed, exists, expected) in [
        (Subtree, "apps", &same, true, None),
        (Subtree, "apps", &same, false, Some(LocationMissing)),
        (Subtree, "vendor", &same, true, None),
        (Exclude, "apps", &same, true, None),
        (Exclude, "apps", &same, false, None),
        (Repository, "apps/api", &same, true, None),
        (Repository, "apps/api", &same, false, Some(LocationMissing)),
        (Repository, "apps/ui", &same, true, None),
        (Repository, "apps", &same, true, Some(BoundaryLost)),
        (Repository, "apps/apiary", &same, true, Some(BoundaryLost)),
        (Repository, "vendor", &same, true, Some(BoundaryUncertain)),
        (
            Repository,
            "vendor/lib",
            &same,
            true,
            Some(BoundaryUncertain),
        ),
        (
            Repository,
            "apps/api",
            &unexamined,
            true,
            Some(BoundaryUncertain),
        ),
        (Repository, "apps/api", &cut, true, Some(BoundaryUncertain)),
        (Subtree, "apps", &other, true, Some(RootReplaced)),
        (Repository, "apps/api", &other, true, Some(RootReplaced)),
        (Exclude, "apps", &other, true, Some(RootReplaced)),
        (Subtree, "apps", &unproven, true, Some(RootReplaced)),
        (Exclude, "apps", &unproven, false, Some(RootReplaced)),
        (Subtree, "apps", &removed, true, Some(FolderRemoved)),
        (Repository, "apps/api", &removed, true, Some(FolderRemoved)),
        (Exclude, "apps", &removed, true, Some(FolderRemoved)),
    ] {
        assert_eq!(
            review(mode, path, reviewed, observed, exists),
            expected,
            "{mode:?} {path} {observed:?} {exists}"
        );
    }
}

#[test]
fn a_rule_set_is_checked_as_a_whole() -> Result<()> {
    use RuleMode::{Exclude, Repository, Subtree};
    let refused = |rules: &[GroupRuleDraft]| {
        validate_drafts(rules)
            .unwrap_err()
            .downcast::<GroupRulesRefused>()
            .unwrap()
    };
    let apps = draft(Subtree, at("1", "3", "apps"));
    assert_eq!(refused(&[]), GroupRulesRefused::NoInclusion);
    assert_eq!(
        refused(&[draft(Exclude, at("1", "3", "apps"))]),
        GroupRulesRefused::NoInclusion
    );
    assert_eq!(
        refused(&[apps.clone(), draft(Exclude, at("1", "3", ""))]),
        GroupRulesRefused::Empty
    );
    assert_eq!(
        refused(&[apps.clone(), apps.clone()]),
        GroupRulesRefused::Duplicate
    );
    let many: Vec<_> = (0..129)
        .map(|n| draft(Subtree, at("1", "3", &format!("d{n}"))))
        .collect();
    assert_eq!(refused(&many), GroupRulesRefused::TooLarge);
    validate_drafts(&many[..128])?;
    // A similar name is another directory, and the same path in another root
    // is another location.
    validate_drafts(&[
        apps.clone(),
        draft(Exclude, at("1", "3", "app")),
        draft(Exclude, at("1", "4", "")),
    ])?;

    let observe = |rule: &GroupRuleDraft| {
        Ok((
            present(1, Some(boundaries(&["apps/api"], &[]))),
            rule.at.path != "gone",
        ))
    };
    let rules = reviewed_rules(
        group("7"),
        &[apps.clone(), draft(Repository, at("1", "3", "apps/api"))],
        observe,
    )?;
    assert_eq!(rules.len(), 2);
    assert!(
        rules
            .iter()
            .all(|rule| rule.review.is_none() && rule.reviewed_root == RootWitness(digest(1)))
    );
    // One rule that would need review refuses the whole edit.
    let error = reviewed_rules(
        group("7"),
        &[apps, draft(Subtree, at("1", "3", "gone"))],
        observe,
    )
    .unwrap_err()
    .downcast::<GroupRulesRefused>()?;
    assert_eq!(
        error,
        GroupRulesRefused::Rule {
            at: at("1", "3", "gone"),
            mode: Subtree,
            reason: RuleReviewReason::LocationMissing
        }
    );
    Ok(())
}

fn rule(mode: RuleMode, at: Location) -> GroupRule {
    GroupRule {
        id: RuleId::group(group("7"), &at, mode),
        at,
        mode,
        reviewed_root: RootWitness(digest(1)),
        review: None,
    }
}
fn saved(members: &[GroupMember]) -> QueryProject {
    QueryProject {
        id: group("7"),
        name: "Payouts".into(),
        definition_revision: CatalogRevision::INITIAL,
        scope_revision: CatalogRevision::INITIAL,
        defaults_revision: CatalogRevision::INITIAL,
        default_indexes: vec![],
        group: GroupSummary::of(members.iter().flat_map(|member| &member.rules)),
        description: None,
    }
}

#[test]
fn a_group_this_reader_cannot_apply_is_refused_whole_and_never_per_member() -> Result<()> {
    use RuleMode::{Exclude, Repository, Subtree};
    let member = |folder: &str, rules: Vec<GroupRule>| GroupMember {
        project_id: group("7"),
        index_id: index(folder),
        revision: CatalogRevision::INITIAL,
        rules,
    };
    let plain = member(
        "1",
        vec![
            rule(Subtree, at("1", "4", "")),
            rule(Subtree, at("1", "3", "apps")),
        ],
    );
    let set = saved(std::slice::from_ref(&plain));
    // The Workbench projection of a plain group (Decision 180 exception).
    let atoms = set.subtree_atoms(&plain)?;
    assert_eq!(
        serde_json::to_value(&atoms.scope)?,
        json!([
            {"source_root_id": root("3"), "kind": "subtree", "path": "apps"},
            {"source_root_id": root("4"), "kind": "subtree", "path": ""},
        ])
    );
    for other in [
        rule(Repository, at("2", "5", "")),
        rule(Exclude, at("2", "5", "drafts")),
    ] {
        let members = [plain.clone(), member("2", vec![other])];
        let set = saved(&members);
        // Member 1 alone looks plain, and is still refused.
        for member in &members {
            assert!(
                set.subtree_atoms(member)
                    .unwrap_err()
                    .is::<GroupFormUnavailable>()
            );
        }
        let locations = set.location_set(&members)?;
        assert_eq!(locations.include.len() + locations.exclude.len(), 3);
        // Leaving a member out cannot silently narrow or widen the group.
        assert!(set.location_set(&members[..1]).is_err());
    }
    let mut broken = plain.clone();
    broken.rules[0].review = Some(RuleReviewReason::LocationMissing);
    let set = saved(std::slice::from_ref(&broken));
    let refusal = set
        .subtree_atoms(&plain)
        .unwrap_err()
        .downcast::<GroupReviewRequired>()?;
    assert_eq!(refusal.rules.len(), 1);
    assert_eq!(refusal.rules[0].id, broken.rules[0].id);
    assert!(set.location_set(&[broken]).is_err());
    Ok(())
}

/// Section 2: only a rule inside what the reader holds can hold a read for
/// review, and a rule outside gives neither an arm nor an exclusion.
#[test]
fn a_rule_outside_what_the_reader_holds_never_refuses() -> Result<()> {
    use RuleMode::{Exclude, Subtree};
    let member = |folder: &str, rules: Vec<GroupRule>| GroupMember {
        project_id: group("7"),
        index_id: index(folder),
        revision: CatalogRevision::INITIAL,
        rules,
    };
    let mut members = [
        member("1", vec![rule(Subtree, at("1", "3", "apps"))]),
        member(
            "2",
            vec![
                rule(Subtree, at("2", "5", "")),
                rule(Exclude, at("2", "5", "drafts")),
            ],
        ),
    ];
    members[1].rules[0].review = Some(RuleReviewReason::LocationMissing);
    let set = saved(&members);
    let first = |rule: &GroupRule| rule.at.index_id == index("1");
    let held = set.location_set_within(&members, first)?;
    assert_eq!(held.include.len(), 1);
    assert_eq!(held.include[0].at, at("1", "3", "apps"));
    assert_eq!(held.exclude, []);
    let refusal = set
        .location_set_within(&members, |rule| !first(rule))
        .unwrap_err()
        .downcast::<GroupReviewRequired>()?;
    assert_eq!(refusal.rules.len(), 1);
    assert_eq!(refusal.rules[0].id, members[1].rules[0].id);
    // The rule beside it, which needs no review, refuses nothing.
    let drafts = set.location_set_within(&members, |rule| rule.mode == Exclude)?;
    assert_eq!(drafts.include, []);
    assert_eq!(drafts.exclude, [at("2", "5", "drafts")]);
    // An incomplete roster is refused, whatever the reader holds.
    assert!(set.location_set_within(&members[..1], first).is_err());
    Ok(())
}

fn folder(id: &str, source: &str, available: bool, exclusions: Vec<Location>) -> FolderPolicy {
    FolderPolicy {
        index_id: index(id),
        roots: BTreeSet::from([root(source)]),
        available,
        exclusions,
    }
}

/// Folder 1 is `Work`, and folder 2 is `Work/specs/payments`, registered on
/// its own. Root 3 belongs to folder 1 and root 4 to folder 2.
#[test]
fn a_denial_follows_the_directory_through_both_registrations() {
    let nested = [RootOverlap {
        outer: root("3"),
        inner: root("4"),
        path: "specs/payments".into(),
    }];
    let project = |folders: &[FolderPolicy]| {
        let one = AvailabilitySnapshot::project(1, folders, &nested, &BTreeSet::new());
        let mut reversed = folders.to_vec();
        reversed.reverse();
        assert_eq!(
            one,
            AvailabilitySnapshot::project(1, &reversed, &nested, &BTreeSet::new()),
            "the registration order changed the result"
        );
        one
    };

    // The inner folder is off: an enabled ancestor cannot reach it.
    let policy = project(&[
        folder("1", "3", true, vec![]),
        folder("2", "4", false, vec![]),
    ]);
    assert!(policy.permits(&at("1", "3", "specs/other.md")));
    assert!(policy.permits(&at("1", "3", "specs/payments-old/a.md")));
    assert!(!policy.permits(&at("1", "3", "specs/payments/a.md")));
    assert!(policy.folder(index("1")).is_some());
    assert!(policy.folder(index("2")).is_none());

    // The outer folder is off: its files stay withheld through the inner one.
    let policy = project(&[
        folder("1", "3", false, vec![]),
        folder("2", "4", true, vec![]),
    ]);
    assert!(policy.folder(index("1")).is_none());
    assert!(policy.folder(index("2")).is_none());

    // Both are on. Each exclusion also applies to the other registration.
    let policy = project(&[
        folder("1", "3", true, vec![at("1", "3", "specs/payments/drafts")]),
        folder("2", "4", true, vec![at("2", "4", "private")]),
    ]);
    for (location, permitted) in [
        (at("1", "3", "specs/payments/current/a.md"), true),
        (at("1", "3", "specs/payments/drafts/a.md"), false),
        (at("1", "3", "specs/payments/private/a.md"), false),
        (at("2", "4", "current/a.md"), true),
        (at("2", "4", "drafts/a.md"), false),
        (at("2", "4", "private/a.md"), false),
        (at("2", "4", "drafts-old/a.md"), true),
    ] {
        assert_eq!(policy.permits(&location), permitted, "{location:?}");
    }

    // An exclusion above the inner folder withholds all of it.
    let policy = project(&[
        folder("1", "3", true, vec![at("1", "3", "specs")]),
        folder("2", "4", true, vec![]),
    ]);
    assert!(policy.folder(index("2")).is_none());
}

#[test]
fn an_alias_an_unproven_root_and_an_unknown_folder_stay_withheld() {
    // The same directory registered twice.
    let same = [RootOverlap {
        outer: root("3"),
        inner: root("4"),
        path: String::new(),
    }];
    let folders = [
        folder("1", "3", true, vec![at("1", "3", "drafts")]),
        folder("2", "4", true, vec![]),
    ];
    let policy = AvailabilitySnapshot::project(5, &folders, &same, &BTreeSet::new());
    assert!(!policy.permits(&at("2", "4", "drafts/a.md")));
    assert!(policy.permits(&at("2", "4", "a.md")));
    let unproven = AvailabilitySnapshot::project(5, &folders, &[], &BTreeSet::from([root("4")]));
    assert!(unproven.folder(index("2")).is_none());
    assert_eq!(
        unproven.denials(index("2"))[0].cause,
        DenialCause::ContainmentUnproven
    );
    assert!(unproven.folder(index("9")).is_none());
    assert!(!unproven.permits(&at("9", "3", "a.md")));
    // A root that is not registered is not permitted either.
    assert!(!policy.permits(&at("1", "9", "a.md")));
}

#[test]
fn an_availability_record_has_reviewed_roots_exactly_while_it_is_on() -> Result<()> {
    let record = |enabled: bool, roots: Value, review: Value| -> Result<AgentAvailability> {
        let mut value = json!({
            "index_id": index("1"), "enabled": enabled, "revision": 2,
            "roots": roots, "exclusions": [],
        });
        if !review.is_null() {
            value["review"] = review;
        }
        Ok(serde_json::from_value(value)?)
    };
    let one = json!([{"source_root_id": root("3"), "witness": digest(1)}]);
    record(true, one.clone(), Value::Null)?.validate()?;
    record(true, one.clone(), json!("exclusion_missing"))?.validate()?;
    record(false, json!([]), Value::Null)?.validate()?;
    assert!(record(true, json!([]), Value::Null)?.validate().is_err());
    assert!(record(false, one, Value::Null)?.validate().is_err());
    assert!(
        record(false, json!([]), json!("root_replaced"))?
            .validate()
            .is_err()
    );
    // An exclusion without a witness is kept only while the folder is off.
    let excluded = |enabled: bool, witness: Value| -> Result<AgentAvailability> {
        let private = at("1", "3", "private");
        let roots = if enabled {
            json!([{"source_root_id": root("3"), "witness": digest(1)}])
        } else {
            json!([])
        };
        Ok(serde_json::from_value(json!({
            "index_id": index("1"), "enabled": enabled, "revision": 2, "roots": roots,
            "exclusions": [{
                "id": RuleId::agent_exclusion(&private), "at": private, "witness": witness}],
        }))?)
    };
    excluded(true, json!(digest(2)))?.validate()?;
    excluded(false, Value::Null)?.validate()?;
    assert!(excluded(true, Value::Null)?.validate().is_err());
    Ok(())
}

/// A denial holds for every name that a file system may give its directory,
/// whatever the platform: written here by hand for each class of the rule.
#[test]
fn a_denial_covers_every_spelling_that_may_name_its_directory() {
    let snapshot = |excluded: &str| {
        AvailabilitySnapshot::project(
            1,
            &[folder("1", "3", true, vec![at("1", "3", excluded)])],
            &[],
            &BTreeSet::new(),
        )
    };
    let denied = |excluded: &str, path: &str| !snapshot(excluded).permits(&at("1", "3", path));
    for (excluded, path, expected) in [
        // ASCII names that differ only in case, and ones that differ more.
        ("build", "Build/a.md", true),
        ("Build", "BUILD/x/a.md", true),
        ("build", "built/a.md", false),
        ("build", "builds/a.md", false),
        ("a/build", "A/Build/c.md", true),
        ("a/build", "b/build/c.md", false),
        // Both names have a character outside ASCII: another case, the
        // decomposed form, and an unrelated name are all possibly the same.
        ("privé", "PRIVÉ/a.md", true),
        ("privé", "prive\u{301}/a.md", true),
        ("日本", "中国/a.md", true),
        // An ASCII name and one that can become it.
        ("key", "\u{212a}ey/a.md", true),
        ("\u{212a}ey", "KEY/a.md", true),
        ("src", "\u{17f}rc/a.md", true),
        ("strasse", "stra\u{df}e/a.md", true),
        ("STRASSE", "stra\u{1e9e}e/a.md", true),
        ("file", "\u{fb01}le/a.md", true),
        ("items", "\u{131}tems/a.md", true),
        ("items", "\u{130}tems/a.md", true),
        ("a;b", "a\u{37e}b/c.md", true),
        ("a`b", "a\u{1fef}b/c.md", true),
        ("ab", "a\u{200c}b/c.md", true),
        // An ASCII name and one that cannot become it.
        ("prive", "privé/a.md", false),
        ("docs", "privé/a.md", false),
        ("strasse", "stra\u{df}/a.md", false),
        ("privé", "docs/a.md", false),
        // A character this table cannot classify (unassigned in its Unicode
        // version) makes any two names possibly one.
        ("docs", "a\u{378}/b.md", true),
    ] {
        assert_eq!(
            denied(excluded, path),
            expected,
            "{excluded} against {path}"
        );
    }
}

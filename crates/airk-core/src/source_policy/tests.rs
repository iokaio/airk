// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::{
    generated_files::{KeptFolder, RULE},
    identity::Incarnation,
    index_catalog::PathScope,
    size_exclusions::{SizeExclusion, SizeLimit},
};

#[test]
fn live_reserved_source_paths_match_independent_native_component_cases() {
    for (path, root_reserved, retained_archive) in [
        ("/home/u/.airk/agent-edits/v1/tx/prepared", true, true),
        ("/home/u/.airk/agent-edits", true, true),
        ("/home/u/.AIRK/AGENT-EDITS/v99/before", true, true),
        ("/home/u/.airk", true, false),
        ("/home/u/.airk/models/explicit.bin", true, false),
        ("/home/u/.airk/agent-edits-other/x", true, false),
        ("/home/u/.airk-neighbor/agent-edits/x", false, false),
        ("/home/u/not.airk/agent-edits", false, false),
        ("/home/u/.airk\\agent-edits/prepared", false, false),
        (r"C:\Users\u\.airk\agent-edits\v1\tx\prepared", true, true),
        (r"C:\Users\u\.AIRK/agent-edits/v2/tx/before", true, true),
        (r"\\?\C:\Users\u\.airk\agent-edits\v1", true, true),
        (r"\\?\UNC\host\share\.airk\agent-edits\v1", true, true),
        (r"\\host\share\.airk-neighbor\agent-edits", false, false),
    ] {
        assert_eq!(
            source_root_is_reserved(path),
            root_reserved,
            "source root: {path}"
        );
        assert_eq!(
            retained_agent_edit_path(path),
            retained_archive,
            "protected input: {path}"
        );
    }
}

fn fixture() -> Result<SourcePolicy> {
    let fixtures: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/research/contracts-v190/fixtures.json"
    ))?)?;
    Ok(serde_json::from_value(
        fixtures["policy_cases"][0]["value"].clone(),
    )?)
}

#[test]
fn native_policy_format_matches_the_approved_positive_and_negative_wire_cases() -> Result<()> {
    let fixtures: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/research/contracts-v190/fixtures.json"
    ))?)?;
    for case in fixtures["policy_cases"].as_array().unwrap() {
        let valid = serde_json::from_value::<SourcePolicy>(case["value"].clone())
            .and_then(|policy| policy.validate().map_err(serde::de::Error::custom))
            .is_ok();
        assert_eq!(valid, case["valid"].as_bool().unwrap(), "{}", case["name"]);
    }
    Ok(())
}

#[test]
fn denies_win_across_alias_changes_and_positive_empty_is_not_all() -> Result<()> {
    let mut policy = fixture()?;
    policy.validate()?;
    let root = policy.roots[0].id;
    assert!(policy.allows_canonical(root, "src/public.rs"));
    assert!(!policy.allows_canonical(root, "private/secret.rs"));
    assert!(policy.allows_canonical(root, "private-other/public.rs"));
    assert!(!policy.allows_canonical(
        SourceRootId::from_identity(Incarnation::from_bytes([9; 16])),
        "src/public.rs"
    ));
    let digest = policy.identity()?;
    policy.roots[0].aliases.push("renamed-source".into());
    policy.validate()?;
    assert_ne!(policy.identity()?, digest);
    assert!(!policy.allows_canonical(root, "private/secret.rs"));
    policy.positive_includes = Some(vec![ScopeAtom {
        source_root_id: root,
        kind: PathScope::Subtree,
        path: String::new(),
    }]);
    policy.validate()?;
    assert!(!policy.allows_canonical(root, "private/secret.rs"));
    policy.positive_includes = Some(vec![]);
    policy.validate()?;
    assert!(!policy.allows_canonical(root, "src/public.rs"));
    Ok(())
}

#[test]
fn policies_reject_duplicate_unknown_and_future_authority() -> Result<()> {
    let policy = fixture()?;
    let mut duplicate = policy.clone();
    duplicate.roots.push(duplicate.roots[0].clone());
    assert!(duplicate.validate().is_err());
    let mut future = policy.clone();
    future.denies[0].created_epoch = CatalogRevision::INITIAL.next()?;
    assert!(future.validate().is_err());
    let mut unknown = policy.clone();
    unknown.denies[0].source_root_id =
        SourceRootId::from_identity(Incarnation::from_bytes([9; 16]));
    assert!(unknown.validate().is_err());
    let mut oversized = policy.clone();
    oversized.roots[0].aliases = vec!["é".repeat(65)];
    assert!(oversized.validate().is_err());
    let mut incompatible = serde_json::to_value(policy)?;
    incompatible["schema"] = "airk.source-policy/2".into();
    assert!(
        serde_json::from_value::<SourcePolicy>(incompatible)?
            .validate()
            .is_err()
    );
    Ok(())
}

fn trim_change(policy: &SourcePolicy, kind: PathScope, path: &str) -> PolicyChange {
    PolicyChange::Trim {
        rule_id: DenyId::from_identity(Incarnation::from_bytes([42; 16])),
        selector: ScopeAtom {
            source_root_id: policy.roots[0].id,
            kind,
            path: path.into(),
        },
    }
}

#[test]
fn trim_preview_preserves_bindings_and_existing_denies_and_rejects_stale_review() -> Result<()> {
    let policy = fixture()?;
    let original = serde_json::to_vec(&policy)?;
    let change = trim_change(&policy, PathScope::Subtree, "src/private");
    let preview = policy.preview_change(policy.identity()?, change.clone())?;
    preview.validate_against(&policy)?;
    assert_eq!(preview.before_epoch, policy.epoch);
    assert_eq!(preview.after.epoch, policy.epoch.next()?);
    assert_eq!(preview.after.roots, policy.roots);
    assert_eq!(preview.after.index_id, policy.index_id);
    assert_eq!(preview.after.owner_binding, policy.owner_binding);
    assert_eq!(preview.after.collection, policy.collection);
    assert_eq!(preview.after.namespace, policy.namespace);
    assert_eq!(preview.after.positive_includes, policy.positive_includes);
    assert_eq!(&preview.after.denies[..policy.denies.len()], policy.denies);
    assert!(
        !preview
            .after
            .allows_canonical(policy.roots[0].id, "src/private/new.rs")
    );
    assert!(
        preview
            .after
            .allows_canonical(policy.roots[0].id, "src/private-other/new.rs")
    );
    assert!(
        preview
            .after
            .preview_change(policy.identity()?, change)
            .is_err()
    );
    assert_eq!(serde_json::to_vec(&policy)?, original);
    Ok(())
}

#[test]
fn serialized_trim_preview_cannot_replace_its_successor_or_operation() -> Result<()> {
    let policy = fixture()?;
    let preview = policy.preview_change(
        policy.identity()?,
        trim_change(&policy, PathScope::Exact, "src/a.rs"),
    )?;
    let encoded = serde_json::to_vec(&preview)?;
    let roundtrip: PolicyChangePreview = serde_json::from_slice(&encoded)?;
    roundtrip.validate_against(&policy)?;
    let mut changed = preview.clone();
    changed.after.denies.clear();
    assert!(changed.validate_against(&policy).is_err());
    changed = preview.clone();
    changed.after.roots[0].canonical_path = "/different-root".into();
    assert!(changed.validate_against(&policy).is_err());
    changed = preview.clone();
    changed.change = trim_change(&policy, PathScope::Subtree, "src");
    assert!(changed.validate_against(&policy).is_err());
    changed = preview;
    changed.before_epoch = policy.epoch.next()?;
    assert!(changed.validate_against(&policy).is_err());
    Ok(())
}

#[test]
fn explicit_unblock_preserves_other_denies_and_cannot_remove_split_fences() -> Result<()> {
    let policy = fixture()?;
    let added = policy
        .preview_change(
            policy.identity()?,
            trim_change(&policy, PathScope::Exact, "src/a.rs"),
        )?
        .after;
    let rule = added.denies.last().unwrap().rule_id;
    let unblocked =
        added.preview_change(added.identity()?, PolicyChange::Unblock { rule_id: rule })?;
    assert_eq!(unblocked.after.denies, policy.denies);
    assert_eq!(unblocked.after.epoch, added.epoch.next()?);
    assert!(
        unblocked
            .after
            .allows_canonical(policy.roots[0].id, "src/a.rs")
    );
    assert!(
        policy
            .preview_change(policy.identity()?, PolicyChange::Unblock { rule_id: rule })
            .is_err()
    );
    Ok(())
}

#[test]
fn trim_rejections_leave_the_original_policy_unchanged() -> Result<()> {
    let policy = fixture()?;
    let original = serde_json::to_vec(&policy)?;
    let root = policy.roots[0].id;
    for path in [
        "../private",
        "a/../private",
        "/private",
        "a\\private",
        "a//private",
        "a/",
        "C:private",
        "",
    ] {
        assert!(
            policy
                .preview_change(
                    policy.identity()?,
                    trim_change(&policy, PathScope::Exact, path)
                )
                .is_err(),
            "{path}"
        );
    }
    let mut unknown = trim_change(&policy, PathScope::Exact, "valid.rs");
    if let PolicyChange::Trim { selector, .. } = &mut unknown {
        selector.source_root_id = SourceRootId::from_identity(Incarnation::from_bytes([99; 16]));
    }
    assert!(policy.preview_change(policy.identity()?, unknown).is_err());
    for rule in &policy.denies {
        assert!(
            policy
                .preview_change(
                    policy.identity()?,
                    PolicyChange::Trim {
                        rule_id: DenyId::from_identity(Incarnation::from_bytes([43; 16])),
                        selector: rule.atom(),
                    }
                )
                .is_err()
        );
        assert!(
            policy
                .preview_change(
                    policy.identity()?,
                    PolicyChange::Trim {
                        rule_id: rule.rule_id,
                        selector: ScopeAtom {
                            source_root_id: root,
                            kind: PathScope::Exact,
                            path: "other.rs".into()
                        },
                    }
                )
                .is_err()
        );
    }
    let mut exhausted = policy.clone();
    exhausted.epoch = CatalogRevision::try_from(i64::MAX as u64)?;
    assert!(
        exhausted
            .preview_change(
                exhausted.identity()?,
                trim_change(&exhausted, PathScope::Exact, "valid.rs")
            )
            .is_err()
    );
    assert_eq!(serde_json::to_vec(&policy)?, original);
    Ok(())
}

#[test]
fn bounded_generated_trim_cases_never_expand_eligibility() -> Result<()> {
    let mut policy = fixture()?;
    let root = policy.roots[0].id;
    // Fixed, original UTF-8 cases. These are canonical component spellings;
    // filesystem case/alias resolution remains the native adapter's obligation.
    for component in ["a", "café", "日本語", "δ", "dot.name", "under_score"] {
        for kind in [PathScope::Exact, PathScope::Subtree] {
            let path = format!("generated/{component}");
            let next = policy
                .preview_change(policy.identity()?, trim_change(&policy, kind, &path))?
                .after;
            for suffix in ["", "/child.rs", "-sibling", ".rs"] {
                let candidate = format!("{path}{suffix}");
                assert!(
                    !next.allows_canonical(root, &candidate)
                        || policy.allows_canonical(root, &candidate)
                );
                if suffix.is_empty() || kind == PathScope::Subtree && suffix.starts_with('/') {
                    assert!(!next.allows_canonical(root, &candidate));
                }
            }
        }
    }
    policy.positive_includes = Some(vec![]);
    let next = policy
        .preview_change(
            policy.identity()?,
            trim_change(&policy, PathScope::Subtree, ""),
        )?
        .after;
    assert!(!next.allows_canonical(root, "new/file.rs"));
    Ok(())
}

#[test]
fn trim_capacity_failure_preserves_every_existing_rule() -> Result<()> {
    let mut policy = fixture()?;
    let root = policy.roots[0].id;
    for number in policy.denies.len()..MAX_ATOMS {
        policy.denies.push(DenyRule {
            source_root_id: root,
            kind: PathScope::Exact,
            path: format!("generated/{number}.rs"),
            rule_id: format!("deny_{:032x}", number + 1000).parse()?,
            reason: DenyReason::Trim,
            created_epoch: policy.epoch,
            size: None,
        });
    }
    let digest = policy.identity()?;
    let original = serde_json::to_vec(&policy)?;
    assert!(
        policy
            .preview_change(
                digest,
                trim_change(&policy, PathScope::Exact, "overflow.rs")
            )
            .is_err()
    );
    assert_eq!(policy.identity()?, digest);
    assert_eq!(serde_json::to_vec(&policy)?, original);
    Ok(())
}

#[test]
fn first_trim_uses_epoch_one_and_rejects_unavailable_or_rebound_indexes() -> Result<()> {
    use crate::{
        index_catalog::{IndexDefinition, PolicyReference, SourceImportState},
        service::ProjectRegistration,
    };
    let template = fixture()?;
    let index = IndexDefinition {
        id: template.index_id,
        name: "Original fixture index".into(),
        backing: ProjectRegistration::new(
            template.roots[0].canonical_path.clone(),
            "/fixtures/index-data".into(),
            template.collection.clone(),
        )?,
        definition_revision: CatalogRevision::INITIAL,
        source_revision: CatalogRevision::INITIAL,
        policy: None,
        tombstone: false,
        source_import: SourceImportState::Complete,
        description: None,
        index_data: None,
    };
    let rule_id = DenyId::from_identity(Incarnation::from_bytes([42; 16]));
    let selector = ScopeAtom {
        source_root_id: template.roots[0].id,
        kind: PathScope::Subtree,
        path: "private".into(),
    };
    let first =
        SourcePolicy::initial_trim(&index, template.roots.clone(), rule_id, selector.clone())?;
    assert_eq!(first.epoch, CatalogRevision::INITIAL);
    assert_eq!(first.denies[0].created_epoch, CatalogRevision::INITIAL);
    assert_eq!(first.owner_binding, index.backing.binding);
    assert_eq!(first.index_id, index.id);
    assert_eq!(first.denies.len(), 1);
    assert!(!first.allows_canonical(selector.source_root_id, "private/new.rs"));
    for variant in 0..3 {
        let mut unavailable = index.clone();
        match variant {
            0 => unavailable.tombstone = true,
            1 => unavailable.source_import = SourceImportState::PendingMetadata,
            _ => {
                unavailable.policy = Some(PolicyReference {
                    epoch: first.epoch,
                    digest: first.identity()?,
                })
            }
        }
        assert!(
            SourcePolicy::initial_trim(
                &unavailable,
                template.roots.clone(),
                rule_id,
                selector.clone()
            )
            .is_err()
        );
    }
    let mut rebound = template.roots.clone();
    rebound[0].canonical_path = "/fixtures/other-source".into();
    assert!(SourcePolicy::initial_trim(&index, rebound, rule_id, selector.clone()).is_err());
    let mut unknown = selector;
    unknown.source_root_id = SourceRootId::from_identity(Incarnation::from_bytes([99; 16]));
    assert!(SourcePolicy::initial_trim(&index, template.roots.clone(), rule_id, unknown).is_err());
    Ok(())
}

/// Records that AIRK 1.10.2 wrote. They must keep their bytes, and with them
/// the digests that jobs and receipts name.
#[test]
fn records_of_an_earlier_version_keep_their_bytes_and_digest() -> Result<()> {
    let policy = include_str!("fixtures/policy-1.10.2.json").trim_end();
    let read = serde_json::from_str::<SourcePolicy>(policy)?;
    read.validate()?;
    assert_eq!(serde_json::to_string(&read)?, policy);
    assert_eq!(
        read.identity()?.to_string(),
        "9e2774139bf5bedd5ac1a947606144fc45696f78ba7e785023465d21104d2167"
    );
    let snapshot = include_str!("fixtures/policy-snapshot-1.10.2.json").trim_end();
    let read = serde_json::from_str::<crate::catalog_policy::PolicySnapshot>(snapshot)?;
    read.validate()?;
    assert_eq!(serde_json::to_string(&read)?, snapshot);
    Ok(())
}

/// The stored form of size exclusions beside a `trim` rule. The digest comes
/// from the bytes of the file, computed outside this code.
#[test]
fn a_policy_with_size_exclusions_has_one_stored_form() -> Result<()> {
    let policy = include_str!("fixtures/policy-size-1.10.3.json").trim_end();
    let read = serde_json::from_str::<SourcePolicy>(policy)?;
    read.validate()?;
    assert_eq!(serde_json::to_string(&read)?, policy);
    assert_eq!(
        read.identity()?.to_string(),
        "1623658d84f0fa8a76f2a316d5544ddb19bf87e23243c7423017c07a4ff3c689"
    );
    let root = read.roots[0].id;
    assert!(!read.allows_canonical(root, "testdata/a/b.txt"));
    assert!(read.allows_canonical(root, "testdata-2/b.txt"));
    Ok(())
}

fn size_of(limit: SizeLimit) -> SizeExclusion {
    SizeExclusion {
        limit,
        allowed: 100,
        measured: 130,
        source_bytes: 40,
        files: 3,
        extracted_bytes: (limit == SizeLimit::ExtractedBytes).then_some(50),
    }
}

fn size_rule(policy: &SourcePolicy, id: u8, path: &str) -> SizeRule {
    SizeRule {
        rule_id: DenyId::from_identity(Incarnation::from_bytes([id; 16])),
        source_root_id: policy.roots[0].id,
        path: path.into(),
        size: size_of(SizeLimit::SourceBytes),
    }
}

fn changed(policy: &SourcePolicy, change: PolicyChange) -> Result<SourcePolicy> {
    let preview = policy.preview_change(policy.identity()?, change)?;
    preview.validate_against(policy)?;
    Ok(preview.after)
}

/// The rules as `reason path`, in order.
fn rules(policy: &SourcePolicy) -> Vec<String> {
    policy
        .denies
        .iter()
        .map(|rule| {
            let reason = match rule.reason {
                DenyReason::Trim => "trim",
                DenyReason::Size => "size",
            };
            format!("{reason} {}", rule.path)
        })
        .collect()
}

#[test]
fn a_size_exclusion_needs_numbers_that_fit_its_limit() -> Result<()> {
    let policy = fixture()?;
    let valid = |edit: fn(&mut DenyRule)| {
        let mut policy = policy.clone();
        let rule = &mut policy.denies[0];
        rule.reason = DenyReason::Size;
        rule.path = "testdata".into();
        rule.kind = PathScope::Subtree;
        rule.size = Some(size_of(SizeLimit::SourceBytes));
        edit(rule);
        policy.validate().is_ok()
    };
    type Edit = fn(&mut DenyRule);
    let cases: [(Edit, bool); 17] = [
        (|_| {}, true),
        (|rule| rule.size = Some(size_of(SizeLimit::Files)), true),
        (
            |rule| rule.size = Some(size_of(SizeLimit::ExtractedBytes)),
            true,
        ),
        // Many empty files can exceed the limit on files, not one on bytes.
        (
            |rule| {
                rule.size = Some(SizeExclusion {
                    source_bytes: 0,
                    ..size_of(SizeLimit::Files)
                })
            },
            true,
        ),
        (|rule| rule.size.as_mut().unwrap().source_bytes = 0, false),
        (|rule| rule.size.as_mut().unwrap().files = 0, false),
        (|rule| rule.size.as_mut().unwrap().allowed = 0, false),
        (|rule| rule.size.as_mut().unwrap().measured = 100, false),
        (
            |rule| rule.size.as_mut().unwrap().extracted_bytes = Some(1),
            false,
        ),
        (
            |rule| {
                rule.size = Some(SizeExclusion {
                    extracted_bytes: None,
                    ..size_of(SizeLimit::ExtractedBytes)
                })
            },
            false,
        ),
        (
            |rule| {
                rule.size = Some(SizeExclusion {
                    extracted_bytes: Some(0),
                    ..size_of(SizeLimit::ExtractedBytes)
                })
            },
            false,
        ),
        (|rule| rule.reason = DenyReason::Trim, false),
        (|rule| rule.size = None, false),
        (|rule| rule.path = "a/b".into(), true),
        (|rule| rule.path = "a/../b".into(), false),
        (|rule| rule.path = String::new(), false),
        (|rule| rule.kind = PathScope::Exact, false),
    ];
    for (case, (edit, expected)) in cases.into_iter().enumerate() {
        assert_eq!(valid(edit), expected, "case {case}");
    }
    Ok(())
}

#[test]
fn leaving_folders_out_keeps_every_rule_of_the_user() -> Result<()> {
    let policy = fixture()?;
    let after = changed(
        &policy,
        PolicyChange::LeaveOutForSize {
            rules: vec![
                size_rule(&policy, 42, "testdata"),
                size_rule(&policy, 43, "corpus"),
            ],
            generated_files: None,
        },
    )?;
    assert_eq!(&after.denies[..policy.denies.len()], policy.denies);
    assert_eq!(
        rules(&after),
        ["trim private", "size testdata", "size corpus"]
    );
    assert_eq!(after.denies[1].size, Some(size_of(SizeLimit::SourceBytes)));
    assert_eq!(after.denies[1].created_epoch, after.epoch);
    for rules in [
        vec![],
        vec![size_rule(&policy, 42, "private")],
        vec![size_rule(&policy, 42, "private/large")],
        vec![size_rule(&policy, 42, "a"), size_rule(&policy, 43, "a/b")],
        vec![size_rule(&policy, 42, "a/b"), size_rule(&policy, 43, "a")],
        vec![size_rule(&policy, 42, "a"), size_rule(&policy, 42, "b")],
        vec![size_rule(&policy, 42, "a"), size_rule(&policy, 43, "a")],
    ] {
        assert!(
            changed(
                &policy,
                PolicyChange::LeaveOutForSize {
                    rules,
                    generated_files: None
                }
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn a_later_size_exclusion_takes_the_place_of_the_automatic_ones_below_it() -> Result<()> {
    let policy = fixture()?;
    let leave_out = |policy: &SourcePolicy, first: u8, paths: &[&str]| {
        let rules = paths
            .iter()
            .zip(first..)
            .map(|(path, id)| size_rule(policy, id, path))
            .collect();
        changed(
            policy,
            PolicyChange::LeaveOutForSize {
                rules,
                generated_files: None,
            },
        )
    };
    let runs = leave_out(
        &policy,
        42,
        &["testdata/r1/log", "testdata/r2/log", "corpus"],
    )?;
    let own = changed(
        &runs,
        PolicyChange::Trim {
            rule_id: DenyId::from_identity(Incarnation::from_bytes([60; 16])),
            selector: trim_rule(&policy, 60, "testdata/mine").selector,
        },
    )?;
    let after = leave_out(&own, 70, &["testdata"])?;
    assert_eq!(
        rules(&after),
        [
            "trim private",
            "size corpus",
            "trim testdata/mine",
            "size testdata"
        ]
    );
    Ok(())
}

fn left_out_policy() -> Result<SourcePolicy> {
    let policy = fixture()?;
    changed(
        &policy,
        PolicyChange::LeaveOutForSize {
            rules: vec![
                size_rule(&policy, 42, "testdata"),
                size_rule(&policy, 43, "corpus"),
            ],
            generated_files: None,
        },
    )
}

fn trim_rule(policy: &SourcePolicy, id: u8, path: &str) -> TrimRule {
    TrimRule {
        rule_id: DenyId::from_identity(Incarnation::from_bytes([id; 16])),
        selector: ScopeAtom {
            source_root_id: policy.roots[0].id,
            kind: PathScope::Subtree,
            path: path.into(),
        },
    }
}

#[test]
fn a_replacement_takes_back_only_what_airk_left_out() -> Result<()> {
    let policy = left_out_policy()?;
    let (size, trim) = (policy.denies[1].rule_id, policy.denies[0].rule_id);
    let deeper = || vec![trim_rule(&policy, 50, "testdata/large")];
    let replace = |removed: Vec<DenyId>, added: Vec<TrimRule>| {
        changed(
            &policy,
            PolicyChange::ReplaceSizeExclusions { removed, added },
        )
    };
    let after = replace(vec![size], deeper())?;
    assert_eq!(
        rules(&after),
        ["trim private", "size corpus", "trim testdata/large"]
    );
    let root = policy.roots[0].id;
    assert!(after.allows_canonical(root, "testdata/small/a.txt"));
    assert!(!after.allows_canonical(root, "testdata/large/a.txt"));
    // The same folder, now by the choice of the user.
    assert_eq!(
        rules(&replace(
            vec![size],
            vec![trim_rule(&policy, 50, "testdata")]
        )?),
        ["trim private", "size corpus", "trim testdata"]
    );
    let unknown = DenyId::from_identity(Incarnation::from_bytes([99; 16]));
    for (removed, added) in [
        (vec![], deeper()),
        (vec![size], vec![]),
        (vec![trim], deeper()),
        (vec![size, size], deeper()),
        (vec![unknown], deeper()),
        (vec![size], vec![trim_rule(&policy, 50, "private")]),
        (
            vec![size],
            vec![trim_rule(&policy, 50, "a"), trim_rule(&policy, 51, "a")],
        ),
    ] {
        assert!(replace(removed, added).is_err());
    }
    Ok(())
}

#[test]
fn an_exclusion_of_the_user_takes_the_place_of_the_automatic_ones_it_covers() -> Result<()> {
    let policy = left_out_policy()?;
    let trim = |kind, path: &str| {
        changed(
            &policy,
            PolicyChange::Trim {
                rule_id: DenyId::from_identity(Incarnation::from_bytes([60; 16])),
                selector: ScopeAtom {
                    source_root_id: policy.roots[0].id,
                    kind,
                    path: path.into(),
                },
            },
        )
    };
    assert_eq!(
        rules(&trim(PathScope::Subtree, "testdata")?),
        ["trim private", "size corpus", "trim testdata"]
    );
    assert_eq!(
        rules(&trim(PathScope::Subtree, "")?),
        ["trim private", "trim "],
        "the whole source folder covers them all"
    );
    // A deeper path changes nothing in effect. The review can say so.
    let deeper = trim(PathScope::Subtree, "testdata/large")?;
    assert_eq!(
        rules(&deeper),
        [
            "trim private",
            "size testdata",
            "size corpus",
            "trim testdata/large"
        ]
    );
    let over = |policy: &SourcePolicy, path: &str| {
        policy
            .size_exclusion_over(&trim_rule(policy, 1, path).selector)
            .map(|rule| rule.path.clone())
    };
    assert_eq!(over(&policy, "testdata/large"), Some("testdata".into()));
    assert_eq!(over(&policy, "testdata-2"), None);
    assert_eq!(over(&policy, "private/a"), None, "that is the user's own");
    Ok(())
}

#[test]
fn an_automatic_exclusion_can_be_removed_and_can_be_the_first() -> Result<()> {
    let policy = left_out_policy()?;
    let after = changed(
        &policy,
        PolicyChange::Unblock {
            rule_id: policy.denies[1].rule_id,
        },
    )?;
    assert_eq!(rules(&after), ["trim private", "size corpus"]);

    let template = fixture()?;
    let index = crate::index_catalog::IndexDefinition {
        id: template.index_id,
        name: "Payments".into(),
        backing: crate::service::ProjectRegistration::new(
            template.roots[0].canonical_path.clone(),
            "/fixtures/index-data".into(),
            template.collection.clone(),
        )?,
        definition_revision: CatalogRevision::INITIAL,
        source_revision: CatalogRevision::INITIAL,
        policy: None,
        tombstone: false,
        source_import: crate::index_catalog::SourceImportState::Complete,
        description: None,
        index_data: None,
    };
    let first = |change| SourcePolicy::initial(&index, template.roots.clone(), &change);
    let made = first(PolicyChange::LeaveOutForSize {
        rules: vec![size_rule(&template, 42, "testdata")],
        generated_files: None,
    })?;
    assert_eq!(rules(&made), ["size testdata"]);
    assert_eq!(made.epoch, CatalogRevision::INITIAL);
    let rule_id = policy.denies[1].rule_id;
    assert!(first(PolicyChange::Unblock { rule_id }).is_err());
    assert!(
        first(PolicyChange::ReplaceSizeExclusions {
            removed: vec![rule_id],
            added: vec![trim_rule(&template, 50, "a")],
        })
        .is_err()
    );
    Ok(())
}

/// The marker stays out of records that never had an adjustment, and it never
/// changes the digest of the policy.
#[test]
fn the_adjustment_marker_is_stored_only_while_it_is_open() -> Result<()> {
    let written = include_str!("fixtures/policy-snapshot-1.10.2.json").trim_end();
    let mut snapshot = serde_json::from_str::<crate::catalog_policy::PolicySnapshot>(written)?;
    assert!(!snapshot.size_adjustment_open);
    let digest = snapshot.policy.identity()?;
    snapshot.size_adjustment_open = true;
    let open = serde_json::to_string(&snapshot)?;
    assert_eq!(
        open,
        written.replace(
            r#""last_error":null}"#,
            r#""last_error":null,"size_adjustment_open":true}"#
        )
    );
    let read = serde_json::from_str::<crate::catalog_policy::PolicySnapshot>(&open)?;
    assert!(read.size_adjustment_open);
    assert_eq!(read.policy.identity()?, digest);
    Ok(())
}

/// The index status lists at most 16 folders, the largest first, and says how
/// many there are. Rules of the user are not among them.
#[test]
fn an_index_status_lists_the_largest_folders_and_counts_all() -> anyhow::Result<()> {
    let policy = |rules: &[(&str, &str, Option<u64>)]| -> anyhow::Result<_> {
        let id = |kind: &str, byte: usize| format!("{kind}_{}", format!("{byte:02x}").repeat(16));
        let denies: Vec<_> = rules
            .iter()
            .enumerate()
            .map(|(number, (root, path, bytes))| {
                let mut rule = serde_json::json!({
                    "source_root_id": id("src", if *root == "notes" { 4 } else { 3 }),
                    "kind": "subtree", "path": path, "rule_id": id("deny", number + 1),
                    "reason": if bytes.is_some() { "size" } else { "trim" },
                    "created_epoch": 1,
                });
                if let Some(bytes) = bytes {
                    rule["size"] = serde_json::json!({
                        "limit": "source_bytes", "allowed": 10, "measured": 900,
                        "source_bytes": bytes, "files": 2,
                    });
                }
                rule
            })
            .collect();
        let policy: SourcePolicy = serde_json::from_value(serde_json::json!({
            "schema": POLICY_SCHEMA,
            "index_id": id("idx", 1), "owner_binding": "2".repeat(64),
            "namespace": "collections-1.4", "collection": "fixture", "epoch": 1,
            "roots": [
                {"id": id("src", 3), "canonical_path": "/work", "aliases": [], "owner": true},
                {"id": id("src", 4), "canonical_path": "/notes", "aliases": ["notes"], "owner": false},
            ],
            "positive_includes": null, "denies": denies,
        }))?;
        policy.validate()?;
        Ok(policy)
    };
    assert_eq!(LeftOutForSize::of(&policy(&[("", "private", None)])?), None);

    let names: Vec<_> = (0..17).map(|number| format!("runs/{number:02}")).collect();
    let mut rules: Vec<_> = names
        .iter()
        .zip(1..)
        .map(|(name, bytes)| ("", name.as_str(), Some(bytes)))
        .collect();
    rules.push(("notes", "logs", Some(500)));
    rules.push(("", "private", None));
    let listed = LeftOutForSize::of(&policy(&rules)?).expect("eighteen folders");
    assert_eq!((listed.total, listed.truncated), (18, true));
    let paths: Vec<_> = listed
        .folders
        .iter()
        .map(|folder| (folder.path.as_str(), folder.source_bytes))
        .collect();
    assert_eq!(paths.len(), 16);
    assert_eq!(paths[..2], [("@notes/logs", 500), ("runs/16", 17)]);
    assert_eq!(paths[15], ("runs/02", 3));

    // Very long paths cannot fill a reply either.
    let long = "d".repeat(900);
    let names: Vec<_> = (0..4).map(|number| format!("{number}/{long}")).collect();
    let rules: Vec<_> = names
        .iter()
        .map(|name| ("", name.as_str(), Some(5)))
        .collect();
    let listed = LeftOutForSize::of(&policy(&rules)?).expect("four folders");
    assert_eq!(
        (listed.total, listed.truncated, listed.folders.len()),
        (4, true, 2)
    );
    Ok(())
}

fn choices(on: bool, kept: &[(SourceRootId, &str)]) -> GeneratedFilesChoices {
    let kept = kept.iter().map(|(root, path)| {
        KeptFolders::Folder(KeptFolder {
            root: *root,
            path: (*path).into(),
        })
    });
    GeneratedFilesChoices {
        rule: RULE,
        on,
        kept: kept.collect(),
    }
}

fn choose(on: bool, kept: &[(SourceRootId, &str)]) -> PolicyChange {
    PolicyChange::ChooseGeneratedFiles {
        choices: choices(on, kept),
    }
}

/// `left_out_policy` has the user's `private` and AIRK's own exclusions.
#[test]
fn keeping_a_folder_takes_back_the_size_exclusions_that_meet_it() -> Result<()> {
    let policy = fixture()?;
    let root = policy.roots[0].id;
    let left_out = changed(
        &policy,
        PolicyChange::LeaveOutForSize {
            rules: vec![
                size_rule(&policy, 41, "logs"),
                size_rule(&policy, 42, "runs/a/logs"),
                size_rule(&policy, 43, "runs/b"),
            ],
            generated_files: None,
        },
    )?;
    let paths = |policy: &SourcePolicy| {
        let size = |rule: &&DenyRule| rule.reason == DenyReason::Size;
        let path = |rule: &DenyRule| rule.path.clone();
        policy
            .denies
            .iter()
            .filter(size)
            .map(path)
            .collect::<Vec<_>>()
    };
    let others = left_out.denies.len() - 3;
    for (kept, rest) in [
        ("logs/new", &["runs/a/logs", "runs/b"][..]),
        ("runs/a", &["logs", "runs/b"]),
        ("runs/b", &["logs", "runs/a/logs"]),
        ("runs", &["logs"]),
        ("log", &["logs", "runs/a/logs", "runs/b"]),
    ] {
        let after = changed(&left_out, choose(true, &[(root, kept)]))?;
        assert_eq!(paths(&after), rest, "{kept}");
        assert_eq!(after.denies.len(), others + rest.len(), "{kept}");
        // From then on AIRK cannot leave it out for its size.
        let again = PolicyChange::LeaveOutForSize {
            rules: vec![size_rule(&policy, 44, &format!("{kept}/below"))],
            generated_files: None,
        };
        assert!(changed(&after, again).is_err(), "{kept}");
    }
    // An exclusion of the user stays, and the folder with it.
    let private = &policy.denies[0].path;
    let after = changed(&policy, choose(true, &[(root, private)]))?;
    assert_eq!(after.denies, policy.denies);
    assert!(!after.allows_canonical(root, &format!("{private}/a.txt")));
    Ok(())
}

#[test]
fn the_choices_for_generated_files_stay_when_the_last_one_is_taken_back() -> Result<()> {
    let policy = fixture()?;
    let root = policy.roots[0].id;
    let kept = changed(&policy, choose(true, &[(root, "logs")]))?;
    let after = changed(&kept, choose(true, &[]))?;
    assert_eq!(after.generated_files, Some(choices(true, &[])));
    assert!(
        changed(&after, choose(true, &[])).is_err(),
        "nothing to change"
    );
    let off = changed(&kept, choose(false, &[(root, "logs")]))?;
    assert_eq!(off.generated_files, Some(choices(false, &[(root, "logs")])));
    // AIRK turns the rule on only while nobody chose, and never off.
    let by_airk = |on| PolicyChange::LeaveOutForSize {
        rules: vec![],
        generated_files: Some(choices(on, &[])),
    };
    let turned_on = changed(&policy, by_airk(true))?;
    assert_eq!(turned_on.generated_files, Some(choices(true, &[])));
    assert_eq!(turned_on.denies, policy.denies);
    assert!(changed(&policy, by_airk(false)).is_err());
    assert!(changed(&off, by_airk(true)).is_err());
    // A kept folder belongs to a source folder of the index.
    let unknown = SourceRootId::from_identity(Incarnation::from_bytes([99; 16]));
    assert!(changed(&policy, choose(true, &[(unknown, "logs")])).is_err());
    Ok(())
}

/// 64 long paths do not fit beside a large list of exclusions. Then nothing of
/// the change is saved.
#[test]
fn choices_that_do_not_fit_change_nothing() -> Result<()> {
    let policy = fixture()?;
    let root = policy.roots[0].id;
    let paths = (0..65).map(|at| format!("logs{at:03}")).collect::<Vec<_>>();
    let kept = paths
        .iter()
        .map(|path| (root, path.as_str()))
        .collect::<Vec<_>>();
    assert!(changed(&policy, choose(true, &kept[..64])).is_ok());
    assert!(changed(&policy, choose(true, &kept)).is_err());
    Ok(())
}

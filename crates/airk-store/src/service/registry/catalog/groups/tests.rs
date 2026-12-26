// SPDX-License-Identifier: Apache-2.0
use super::{
    super::fixture::{Folder, apply, library, request},
    *,
};
use airk_core::{
    catalog_management::CatalogOperation,
    group_rules::{GroupRulesRefused, RuleMode},
    identity::Incarnation,
};
use std::fs;

fn group() -> QueryProjectId {
    QueryProjectId::from_identity(Incarnation::from_bytes([9; 16]))
}

fn rule(folder: &Folder, mode: RuleMode, path: &str) -> GroupRuleDraft {
    GroupRuleDraft {
        at: folder.at(path),
        mode,
    }
}

fn create(rules: Vec<GroupRuleDraft>) -> CatalogOperation {
    CatalogOperation::CreateGroup {
        id: group(),
        name: "Notes".into(),
        rules,
    }
}

fn set(revision: u64, rules: Vec<GroupRuleDraft>) -> Result<CatalogOperation> {
    Ok(CatalogOperation::SetGroupRules {
        id: group(),
        expected_scope_revision: revision.try_into()?,
        rules,
    })
}

/// `(mode, path, review)` of every rule, as a reader sees it.
fn seen(registry: &ServiceRegistry) -> Result<Vec<(RuleMode, String, Option<RuleReviewReason>)>> {
    Ok(registry
        .catalog_group(group(), None)?
        .1
        .into_iter()
        .flat_map(|member| member.rules)
        .map(|rule| (rule.mode, rule.at.path, rule.review))
        .collect())
}

fn stored(registry: &ServiceRegistry) -> Result<Vec<Option<String>>> {
    Ok(registry
        .connection
        .prepare("SELECT review FROM group_rules ORDER BY path,mode")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

fn revisions(registry: &ServiceRegistry) -> Result<(u64, u64, u64)> {
    let project = registry.catalog_group(group(), None)?.0;
    Ok((
        state(&registry.connection)?.revision.get(),
        project.scope_revision.get(),
        project.defaults_revision.get(),
    ))
}

#[test]
fn a_group_mixes_folders_and_subtrees_and_an_edit_replaces_the_whole_set() -> Result<()> {
    let (_temp, mut registry, [docs, code]) = library(["docs", "code"])?;
    let start = state(&registry.connection)?.revision.get();
    fs::create_dir_all(docs.root.join("guide/old"))?;
    apply(
        &mut registry,
        1,
        create(vec![
            rule(&docs, RuleMode::Subtree, "guide"),
            rule(&docs, RuleMode::Exclude, "guide/old"),
            rule(&code, RuleMode::Subtree, ""),
        ]),
    )?;
    assert_eq!(revisions(&registry)?, (start + 1, 1, 1));
    let (project, members) = registry.catalog_group(group(), None)?;
    assert!(project.require_ready().is_ok());
    assert_eq!(
        members
            .iter()
            .map(|member| (member.index_id, member.rules.len()))
            .collect::<Vec<_>>(),
        [(docs.index, 2), (code.index, 1)]
    );
    apply(
        &mut registry,
        2,
        set(1, vec![rule(&docs, RuleMode::Subtree, "")])?,
    )?;
    assert_eq!(seen(&registry)?, [(RuleMode::Subtree, String::new(), None)]);
    assert_eq!(revisions(&registry)?, (start + 2, 2, 1));
    assert!(
        registry
            .catalog_group(group(), Some(2.try_into()?))
            .is_err()
    );
    Ok(())
}

#[test]
fn an_edit_refuses_a_rule_that_needs_review_and_changes_nothing() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    let start = state(&registry.connection)?.revision.get();
    fs::write(docs.root.join("file.md"), "# File\n")?;
    let unknown = Folder {
        index: IndexId::from_identity(Incarnation::from_bytes([80; 16])),
        source: docs.source,
        binding: docs.binding,
        root: docs.root.clone(),
    };
    for (rule, reason) in [
        (
            rule(&docs, RuleMode::Subtree, "missing"),
            RuleReviewReason::LocationMissing,
        ),
        // A group holds directories, so a file is not a location.
        (
            rule(&docs, RuleMode::Subtree, "file.md"),
            RuleReviewReason::LocationMissing,
        ),
        // No scan has examined this folder for repositories.
        (
            rule(&docs, RuleMode::Repository, ""),
            RuleReviewReason::BoundaryUncertain,
        ),
        (
            rule(&unknown, RuleMode::Subtree, ""),
            RuleReviewReason::FolderRemoved,
        ),
    ] {
        let request = request(&registry, 1, create(vec![rule]))?;
        let error = registry.catalog_preview(&request).unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<GroupRulesRefused>(),
                Some(GroupRulesRefused::Rule { reason: found, .. }) if *found == reason
            ),
            "{reason:?}: {error:#}"
        );
    }
    assert!(registry.catalog_group(group(), None).is_err());
    assert_eq!(state(&registry.connection)?.revision.get(), start);
    Ok(())
}

#[test]
fn a_lost_directory_is_seen_at_once_stored_by_a_scan_and_cleared_only_by_an_edit() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    for path in ["guide", "api/private"] {
        fs::create_dir_all(docs.root.join(path))?;
    }
    let rules = vec![
        rule(&docs, RuleMode::Subtree, "api"),
        rule(&docs, RuleMode::Exclude, "api/private"),
        rule(&docs, RuleMode::Subtree, "guide"),
    ];
    apply(&mut registry, 1, create(rules.clone()))?;
    assert!(!registry.record_location_reviews(docs.binding)?);
    let before = revisions(&registry)?;
    fs::remove_dir(docs.root.join("guide"))?;
    fs::remove_dir(docs.root.join("api/private"))?;
    let lost = [
        (RuleMode::Subtree, "api".to_owned(), None),
        // A missing exclusion holds again when its directory returns.
        (RuleMode::Exclude, "api/private".to_owned(), None),
        (
            RuleMode::Subtree,
            "guide".to_owned(),
            Some(RuleReviewReason::LocationMissing),
        ),
    ];
    // A read refuses the group, and writes nothing.
    assert_eq!(seen(&registry)?, lost);
    assert!(
        registry
            .catalog_group(group(), None)?
            .0
            .require_ready()
            .is_err()
    );
    assert_eq!(stored(&registry)?, [None, None, None]);
    assert_eq!(revisions(&registry)?, before);

    assert!(registry.record_location_reviews(docs.binding)?);
    assert_eq!(
        stored(&registry)?,
        [None, None, Some("location_missing".to_owned())]
    );
    let recorded = (before.0 + 1, before.1 + 1, before.2);
    assert_eq!(revisions(&registry)?, recorded);
    // The same reason is recorded once, and the returned directory is another
    // one until the owner has seen it.
    fs::create_dir(docs.root.join("guide"))?;
    assert!(!registry.record_location_reviews(docs.binding)?);
    assert_eq!(seen(&registry)?, lost);
    assert_eq!(revisions(&registry)?, recorded);
    fs::create_dir(docs.root.join("api/private"))?;
    apply(&mut registry, 2, set(recorded.1, rules)?)?;
    assert!(seen(&registry)?.iter().all(|(.., review)| review.is_none()));
    Ok(())
}

/// Publish one batch of the folder: what a full scan of its root found, or an
/// ordinary change that no full scan covers.
fn publish(docs: &Folder, scanned: Option<&[&str]>) -> Result<()> {
    publish_scan(
        docs,
        match scanned {
            None => Scan::Unscanned,
            Some(paths) => Scan::Found(airk_core::repository_boundaries::SourceBoundaries {
                repositories: paths
                    .iter()
                    .map(
                        |path| airk_core::repository_boundaries::RepositoryBoundary {
                            path: (*path).into(),
                            evidence:
                                airk_core::repository_boundaries::RepositoryEvidence::GitDirectory,
                        },
                    )
                    .collect(),
                ..Default::default()
            }),
        },
    )
}

/// What one publication of the folder carries.
enum Scan {
    /// An ordinary change that no full scan covers.
    Unscanned,
    /// A full scan of the registered root that found this roster.
    Found(airk_core::repository_boundaries::SourceBoundaries),
    /// A full scan of the registered root that stored no roster for it.
    NoRoster,
    /// A full scan of another set of roots.
    OtherRoots,
    /// A completed check that recorded no root identities.
    NoIdentities,
}

fn publish_scan(docs: &Folder, scan: Scan) -> Result<()> {
    use crate::{
        current::{
            CurrentScope,
            file_checks::ObservedFiles,
            plain_tests::initialize,
            plain_writer::{PlainPublication, PlainResource},
            source_examination::{boundaries_key, encode_boundaries},
        },
        service::collection::Collection,
    };
    use airk_core::index_freshness::{ReconciledScan, scanned_roots_digest};
    let data = docs.root.with_file_name("data-1");
    let root = docs.root.to_str().context("fixture root")?;
    let collection = if data.try_exists()? {
        Collection::existing(&data, root, "folder-1")?
    } else {
        fs::create_dir(&data)?;
        let slot = Incarnation::from_bytes([7; 16]);
        let collection = Collection::initialize(&data, root, "folder-1", slot)?;
        initialize(
            &collection.selected_store()?,
            &CurrentScope {
                root: root.into(),
                collection: "folder-1".into(),
                incarnation: slot,
            },
        )?;
        collection
    };
    let store = collection.selected_store()?;
    // A scan covers the sources of the configuration that is published.
    let sources = {
        let scope = store.current_owned_scope()?.context("fixture scope")?;
        let state = store.current_read(&scope)?.collection_state()?;
        state
            .context("fixture state")?
            .configuration
            .source_identity()
    };
    let lock = store.lock()?;
    let mut writer = store.plain_writer(&lock)?;
    let publication = |key: String, body: Option<Vec<u8>>| PlainPublication {
        changes: vec![],
        resources: vec![PlainResource { key, body }],
        configuration: None,
        recount: false,
    };
    let mut roots =
        vec![airk_process::root_identity::RootIdentity::of(&docs.root)?.canonical_bytes()];
    let has_identities = !matches!(&scan, Scan::NoIdentities);
    let batch = match scan {
        Scan::Unscanned => {
            writer.publish(publication(
                "scan-work".into(),
                Some(b"other work".to_vec()),
            ))?;
            return Ok(());
        }
        Scan::Found(found) => publication(
            boundaries_key(docs.source),
            Some(encode_boundaries(&found)?),
        ),
        // A scan deletes the roster of a root that it did not examine.
        Scan::NoRoster | Scan::NoIdentities => publication(boundaries_key(docs.source), None),
        Scan::OtherRoots => {
            roots.push(b"another root".to_vec());
            publication("scan-work".into(), Some(b"two roots".to_vec()))
        }
    };
    writer.publish_final(
        batch,
        Some(ReconciledScan {
            sources,
            roots: has_identities.then(|| scanned_roots_digest(roots)),
            watch: None,
            refresh: None,
            started_unix_ms: 1,
            completed_unix_ms: 2,
            in_use_files: 0,
        }),
        &ObservedFiles::default(),
    )?;
    Ok(())
}

#[test]
fn missing_exclusions_use_the_last_root_proof_across_partial_publications() -> Result<()> {
    use super::super::{operations::index_record, root_witness::exclusion_roots_digest};
    use airk_core::index_freshness::scanned_roots_digest;
    let (_temp, registry, [docs]) = library(["docs"])?;
    let registration = index_record(&registry.connection, docs.index)?.backing;
    publish_scan(&docs, Scan::Unscanned)?;
    assert_eq!(exclusion_roots_digest(&registration)?, None);
    publish_scan(&docs, Scan::NoIdentities)?;
    assert_eq!(exclusion_roots_digest(&registration)?, None);
    publish_scan(&docs, Scan::NoRoster)?;
    let expected = scanned_roots_digest(vec![
        airk_process::root_identity::RootIdentity::of(&docs.root)?.canonical_bytes(),
    ]);
    assert_eq!(exclusion_roots_digest(&registration)?, Some(expected));
    publish_scan(&docs, Scan::Unscanned)?;
    assert_eq!(exclusion_roots_digest(&registration)?, Some(expected));
    Ok(())
}

#[test]
fn a_repository_rule_trusts_only_a_full_scan_of_the_registered_root() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    fs::create_dir(docs.root.join("apps"))?;
    let rules = vec![rule(&docs, RuleMode::Repository, "apps")];
    let settled = |review| [(RuleMode::Repository, "apps".to_owned(), review)];
    let uncertain = settled(Some(RuleReviewReason::BoundaryUncertain));

    publish(&docs, Some(&["apps"]))?;
    apply(&mut registry, 1, create(rules.clone()))?;
    assert_eq!(seen(&registry)?, settled(None));

    // A publication that no full scan covers settles nothing. A read refuses
    // the rule, and no reason is stored, because the next scan decides.
    publish(&docs, None)?;
    assert_eq!(seen(&registry)?, uncertain);
    assert!(!registry.record_location_reviews(docs.binding)?);
    assert_eq!(stored(&registry)?, [None]);
    publish(&docs, Some(&["apps"]))?;
    assert_eq!(seen(&registry)?, settled(None));

    // Another directory at the same path has not been examined, so the owner
    // cannot approve a repository in it before it was scanned.
    fs::rename(&docs.root, docs.root.with_file_name("away"))?;
    fs::create_dir_all(docs.root.join("apps"))?;
    assert_eq!(
        seen(&registry)?,
        settled(Some(RuleReviewReason::RootReplaced))
    );
    let revision = revisions(&registry)?.1;
    let refused = apply(&mut registry, 2, set(revision, rules.clone())?)
        .err()
        .context("an unexamined repository was approved")?;
    assert!(matches!(
        refused.downcast_ref(),
        Some(GroupRulesRefused::Rule {
            reason: RuleReviewReason::BoundaryUncertain,
            ..
        })
    ));
    publish(&docs, Some(&["apps"]))?;
    apply(&mut registry, 3, set(revision, rules)?)?;
    assert_eq!(seen(&registry)?, settled(None));

    publish(&docs, Some(&[]))?;
    assert!(registry.record_location_reviews(docs.binding)?);
    assert_eq!(stored(&registry)?, [Some("boundary_lost".to_owned())]);
    Ok(())
}

#[test]
fn group_show_needs_no_look_for_a_rule_with_a_stored_review() -> Result<()> {
    use airk_core::catalog_management::{CatalogItem, CatalogKind, CatalogPageRequest};

    let (_temp, mut registry, [docs]) = library(["docs"])?;
    fs::create_dir(docs.root.join("apps"))?;
    publish(&docs, Some(&["apps"]))?;
    apply(
        &mut registry,
        1,
        create(vec![rule(&docs, RuleMode::Repository, "apps")]),
    )?;
    publish(&docs, Some(&[]))?;
    assert!(registry.record_location_reviews(docs.binding)?);
    fs::rename(&docs.root, docs.root.with_file_name("away"))?;
    fs::create_dir_all(docs.root.join("apps"))?;

    let page = registry.catalog_live_group_page(&CatalogPageRequest {
        kind: CatalogKind::Memberships,
        index_id: None,
        project_id: Some(group()),
        after: None,
        expected_catalog_revision: None,
        limit: 8,
        max_bytes: MAX_PAGE_BYTES,
    })?;
    let [CatalogItem::Membership(member)] = page.items.as_slice() else {
        anyhow::bail!("expected one group member");
    };
    assert_eq!(member.rules.len(), 1);
    assert_eq!(member.rules[0].review, Some(RuleReviewReason::BoundaryLost));
    Ok(())
}

/// Only the scan record of the publication being read, over exactly the
/// registered roots, makes a roster count. Anything less is refused on save and
/// on read but stored nowhere. A trusted roster that leaves the repository
/// unsettled is stored until the owner saves the group again.
#[test]
fn a_roster_counts_only_from_the_scan_record_of_its_own_publication() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    fs::create_dir(docs.root.join("apps"))?;
    let rules = vec![rule(&docs, RuleMode::Repository, "apps")];
    let settled = |review| [(RuleMode::Repository, "apps".to_owned(), review)];
    let uncertain = settled(Some(RuleReviewReason::BoundaryUncertain));
    let refused = |result: Result<_>| {
        matches!(
            result
                .err()
                .and_then(|error| error.downcast::<GroupRulesRefused>().ok()),
            Some(GroupRulesRefused::Rule {
                reason: RuleReviewReason::BoundaryUncertain,
                ..
            })
        )
    };

    // No publication, then a publication without any scan record.
    assert!(refused(apply(&mut registry, 1, create(rules.clone()))));
    publish(&docs, None)?;
    assert!(refused(apply(&mut registry, 2, create(rules.clone()))));
    publish(&docs, Some(&["apps"]))?;
    apply(&mut registry, 3, create(rules.clone()))?;
    assert_eq!(seen(&registry)?, settled(None));
    let saved = revisions(&registry)?;

    // A scan of another set of roots proves nothing about this one.
    publish_scan(&docs, Scan::OtherRoots)?;
    assert_eq!(seen(&registry)?, uncertain);
    assert!(!registry.record_location_reviews(docs.binding)?);
    assert_eq!(stored(&registry)?, [None]);
    assert_eq!(revisions(&registry)?, saved);

    // A trusted scan that stored no roster for the root, and one whose gap lies
    // above the repository, leave it unsettled. That is stored once.
    for unsettled in [
        Scan::NoRoster,
        Scan::Found(airk_core::repository_boundaries::SourceBoundaries {
            repositories: vec![airk_core::repository_boundaries::RepositoryBoundary {
                path: "apps".into(),
                evidence: airk_core::repository_boundaries::RepositoryEvidence::GitDirectory,
            }],
            gaps: vec![airk_core::repository_boundaries::BoundaryGap {
                path: String::new(),
                reason: airk_core::repository_boundaries::BoundaryGapReason::DirectoryUnreadable,
            }],
            unlocalized: None,
        }),
    ] {
        publish_scan(&docs, unsettled)?;
        assert_eq!(seen(&registry)?, uncertain);
    }
    assert!(registry.record_location_reviews(docs.binding)?);
    assert_eq!(stored(&registry)?, [Some("boundary_uncertain".to_owned())]);
    let recorded = revisions(&registry)?;
    assert_eq!(recorded, (saved.0 + 1, saved.1 + 1, saved.2));
    assert!(!registry.record_location_reviews(docs.binding)?);
    let revision = recorded.1;
    assert!(refused(apply(
        &mut registry,
        4,
        set(revision, rules.clone())?
    )));

    // A complete scan settles it again, and only a save clears the reason.
    publish(&docs, Some(&["apps"]))?;
    assert_eq!(stored(&registry)?, [Some("boundary_uncertain".to_owned())]);
    apply(&mut registry, 5, set(revision, rules)?)?;
    assert_eq!(stored(&registry)?, [None]);
    assert_eq!(seen(&registry)?, settled(None));

    // The folder's data gone: nothing is known, and nothing is stored.
    fs::remove_dir_all(docs.root.with_file_name("data-1"))?;
    assert_eq!(seen(&registry)?, uncertain);
    assert!(!registry.record_location_reviews(docs.binding)?);
    assert_eq!(stored(&registry)?, [None]);
    Ok(())
}

#[test]
fn a_replaced_or_moved_root_needs_review() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    let rules = vec![
        rule(&docs, RuleMode::Subtree, ""),
        rule(&docs, RuleMode::Exclude, "private"),
    ];
    fs::create_dir(docs.root.join("private"))?;
    apply(&mut registry, 1, create(rules.clone()))?;
    let replaced = Some(RuleReviewReason::RootReplaced);
    let expected = [
        (RuleMode::Subtree, String::new(), replaced),
        (RuleMode::Exclude, "private".to_owned(), replaced),
    ];
    let away = docs.root.with_file_name("moved");
    fs::rename(&docs.root, &away)?;
    assert_eq!(seen(&registry)?, expected, "a moved root");
    fs::create_dir_all(docs.root.join("private"))?;
    assert_eq!(seen(&registry)?, expected, "another directory at the path");
    fs::remove_dir_all(&docs.root)?;
    fs::rename(&away, &docs.root)?;
    assert!(
        seen(&registry)?.iter().all(|(.., review)| review.is_none()),
        "the reviewed directory is back and no scan saw it gone"
    );
    Ok(())
}

#[test]
fn a_removed_folder_keeps_its_rules_in_review_and_gives_up_its_defaults() -> Result<()> {
    let (_temp, mut registry, [docs, code]) = library(["docs", "code"])?;
    apply(
        &mut registry,
        1,
        create(vec![
            rule(&docs, RuleMode::Subtree, ""),
            rule(&code, RuleMode::Subtree, ""),
        ]),
    )?;
    apply(
        &mut registry,
        2,
        CatalogOperation::SetProjectDefaults {
            project_id: group(),
            expected_defaults_revision: CatalogRevision::INITIAL,
            index_ids: vec![docs.index, code.index],
        },
    )?;
    let tx = registry.connection.transaction()?;
    tx.execute(
        "UPDATE index_definitions SET tombstone=1 WHERE id=?1",
        [docs.index.to_string()],
    )?;
    folder_removed(&tx, docs.index)?;
    tx.commit()?;
    let (project, members) = registry.catalog_group(group(), None)?;
    assert!(project.require_ready().is_err());
    assert_eq!(project.default_indexes, [code.index]);
    assert_eq!(
        (
            project.scope_revision.get(),
            project.defaults_revision.get()
        ),
        (2, 3)
    );
    assert_eq!(
        members
            .iter()
            .flat_map(|member| &member.rules)
            .map(|rule| (rule.at.index_id, rule.review))
            .collect::<Vec<_>>(),
        [
            (docs.index, Some(RuleReviewReason::FolderRemoved)),
            (code.index, None)
        ]
    );
    // The owner keeps the rest of the group.
    apply(
        &mut registry,
        3,
        set(2, vec![rule(&code, RuleMode::Subtree, "")])?,
    )?;
    assert!(
        registry
            .catalog_group(group(), None)?
            .0
            .require_ready()
            .is_ok()
    );
    Ok(())
}

#[test]
fn the_second_writer_of_one_revision_is_refused() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    for path in ["a", "b", "c"] {
        fs::create_dir(docs.root.join(path))?;
    }
    let only = |path: &str| vec![rule(&docs, RuleMode::Subtree, path)];
    apply(&mut registry, 1, create(only("a")))?;
    let first = request(&registry, 2, set(1, only("b"))?)?;
    let second = request(&registry, 3, set(1, only("c"))?)?;
    let digests = [
        registry.catalog_preview(&first)?.identity()?,
        registry.catalog_preview(&second)?.identity()?,
    ];
    registry.catalog_apply(&first, digests[0])?;
    assert!(registry.catalog_apply(&second, digests[1]).is_err());
    // Nor does a fresh catalog revision make the old group revision current.
    let late = request(&registry, 4, set(1, only("c"))?)?;
    assert!(registry.catalog_preview(&late).is_err());
    assert_eq!(
        seen(&registry)?,
        [(RuleMode::Subtree, "b".to_owned(), None)]
    );
    Ok(())
}

#[test]
fn an_edit_removes_the_defaults_that_the_group_no_longer_includes() -> Result<()> {
    let (_temp, mut registry, [docs, code]) = library(["docs", "code"])?;
    apply(
        &mut registry,
        1,
        create(vec![
            rule(&docs, RuleMode::Subtree, ""),
            rule(&code, RuleMode::Subtree, ""),
        ]),
    )?;
    let defaults = |revision: u64, index_ids| -> Result<_> {
        Ok(CatalogOperation::SetProjectDefaults {
            project_id: group(),
            expected_defaults_revision: revision.try_into()?,
            index_ids,
        })
    };
    apply(&mut registry, 2, defaults(1, vec![docs.index, code.index])?)?;
    apply(
        &mut registry,
        3,
        set(1, vec![rule(&code, RuleMode::Subtree, "")])?,
    )?;
    let project = registry.catalog_group(group(), None)?.0;
    assert_eq!(project.default_indexes, [code.index]);
    assert_eq!(project.defaults_revision.get(), 3);
    let refused = request(&registry, 4, defaults(3, vec![docs.index])?)?;
    assert!(registry.catalog_preview(&refused).is_err());
    Ok(())
}

#[test]
fn a_folder_whose_sources_are_changing_is_neither_edited_nor_reviewed() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    fs::create_dir(docs.root.join("guide"))?;
    let rules = vec![rule(&docs, RuleMode::Subtree, "guide")];
    apply(&mut registry, 1, create(rules.clone()))?;
    fs::remove_dir(docs.root.join("guide"))?;
    registry.connection.execute(
        "UPDATE index_definitions SET source_import_state='pending_metadata'",
        [],
    )?;
    assert!(!registry.record_location_reviews(docs.binding)?);
    assert_eq!(stored(&registry)?, [None]);
    let edit = request(&registry, 2, set(1, rules)?)?;
    assert!(registry.catalog_preview(&edit).is_err());
    Ok(())
}

/// A group's rules are written with the witnesses the owner reviewed, or not
/// at all.
#[test]
fn a_root_replaced_after_the_preview_makes_the_group_edit_stale() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    let start = state(&registry.connection)?.revision.get();
    let request = request(
        &registry,
        1,
        create(vec![rule(&docs, RuleMode::Subtree, "")]),
    )?;
    let reviewed = registry.catalog_preview(&request)?.identity()?;
    fs::rename(&docs.root, docs.root.with_file_name("away"))?;
    fs::create_dir(&docs.root)?;
    let error = registry.catalog_apply(&request, reviewed).unwrap_err();
    assert_eq!(
        error.downcast_ref::<airk_core::catalog_fences::FencePrepareRejected>(),
        Some(&airk_core::catalog_fences::FencePrepareRejected::StaleReview)
    );
    assert!(registry.catalog_group(group(), None).is_err());
    assert_eq!(stored(&registry)?, Vec::<Option<String>>::new());
    assert_eq!(state(&registry.connection)?.revision.get(), start);
    Ok(())
}

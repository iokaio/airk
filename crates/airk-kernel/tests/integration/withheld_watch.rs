// SPDX-License-Identifier: Apache-2.0
//! The real watch planner beside a branch whose own ignore rules are unavailable.
use airk_core::{
    identity::Incarnation,
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    service::ProjectRegistration,
    service_watch::WatchBackend,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use airk_kernel::source_watch::{Binding, SourceWatcher};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    time::{Duration, Instant},
};

/// The planner watches each directory that it lists, so the watch count shows
/// that it did not list the withheld branch or anything below it.
#[test]
fn the_planner_never_lists_a_withheld_branch_and_still_watches_later_siblings() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let (root, data) = (base.join("source"), base.join("data"));
    fs::create_dir(&data)?;
    for folder in ["a-first", "nested/deep", "private", "z-last/inner"] {
        fs::create_dir_all(root.join(folder))?;
    }
    fs::write(root.join("nested/.git"), "gitdir: ../../elsewhere\n")?;

    let text = |path: &std::path::Path| path.to_str().map(str::to_owned).context("UTF-8 fixture");
    let registration = ProjectRegistration::new(text(&root)?, text(&data)?, "withheld".into())?;
    let id = SourceRootId::from_identity(Incarnation::from_bytes([1; 16]));
    let policy = SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
        owner_binding: registration.binding,
        namespace: "collections-1.4".into(),
        collection: "withheld".into(),
        epoch: CatalogRevision::INITIAL,
        roots: vec![SourceRoot {
            id,
            canonical_path: text(&root)?,
            aliases: vec![],
            owner: true,
        }],
        positive_includes: None,
        denies: vec![DenyRule {
            source_root_id: id,
            kind: PathScope::Subtree,
            path: "private".into(),
            rule_id: DenyId::from_identity(Incarnation::from_bytes([3; 16])),
            reason: DenyReason::Trim,
            created_epoch: CatalogRevision::INITIAL,
            size: None,
        }],
        generated_files: None,
    };
    let mut watcher = SourceWatcher::new();
    ensure!(watcher.install(Binding {
        source_policy: Some(policy),
        registration,
        epoch: 1,
        configuration_observed: true,
        additional_roots: vec![],
        remembered: airk_ingest::remembered_folders::RememberedFolders::none(),
    })?);

    let deadline = Instant::now() + Duration::from_secs(60);
    let planned = loop {
        ensure!(Instant::now() < deadline, "the watch plan did not finish");
        watcher.poll()?;
        if let Some(observed) = watcher.observations(1).pop() {
            break observed;
        }
        std::thread::yield_now();
    };
    assert_eq!(planned.failure, None);
    assert_eq!(planned.backend, WatchBackend::Native);
    assert!(!planned.traversal.context("finished plan")?.unavailable());
    // The root, `a-first`, `z-last` and `z-last/inner`.
    assert_eq!(watcher.counts(), (4, 1));
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! What a complete scan stores about repositories and omitted files, when it is
//! published, and what the index status says about it.
use super::*;
use airk_core::{
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    omitted_files::OmittedFiles,
    repository_boundaries::{BoundaryGapReason, RepositoryEvidence},
    scoped_reads::SourceDescriptor,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use airk_store::current::plain_writer::{PlainPublication, PlainResource};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub(super) fn id(byte: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]))
}

pub(super) fn text(path: &Path) -> Result<String> {
    Ok(path.to_str().context("UTF-8 fixture")?.into())
}

pub(super) fn write(path: PathBuf, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("fixture parent")?)?;
    Ok(std::fs::write(path, bytes)?)
}

/// The folders with a repository, per source root.
type Repositories = BTreeMap<SourceRootId, Vec<String>>;

impl Folder {
    /// The worker's one registry read before a job.
    pub(super) fn catalog(&self, sources: &[(u8, &Path)]) -> Result<()> {
        let sources = sources
            .iter()
            .map(|(byte, root)| {
                Ok(SourceDescriptor {
                    source_root_id: id(*byte),
                    original_root: text(root)?,
                })
            })
            .collect::<Result<_>>()?;
        self.kernel.observe_catalog_sources(sources)
    }

    fn mark_repository(&self, folder: &str) -> Result<()> {
        write(
            self.root.join(folder).join(".git/HEAD"),
            b"ref: refs/heads/main\n",
        )
    }

    fn repositories(&self) -> Result<Repositories> {
        Ok(self
            .kernel
            .current_reader()?
            .source_boundaries()?
            .into_iter()
            .map(|(root, found)| {
                let paths = found.repositories.into_iter().map(|row| row.path);
                (root, paths.collect())
            })
            .collect())
    }

    fn omitted(&self) -> Result<BTreeMap<SourceRootId, OmittedFiles>> {
        self.kernel.current_reader()?.omitted_files()
    }

    fn generation(&self) -> Result<u64> {
        Ok(self.publication()?.generation)
    }

    /// `omissions` of the index status, and of the full status beside it.
    fn reported(&self) -> Result<Option<Value>> {
        let summary = self.kernel.status_summary()?.get("omissions").cloned();
        let full = serde_json::to_value(self.kernel.status()?)?;
        assert_eq!(full.get("omissions"), summary.as_ref(), "one answer");
        Ok(summary)
    }
}

/// No indexed file changes in this test, and each difference still publishes
/// exactly once with the check that found it.
#[test]
fn a_changed_roster_is_published_once_although_no_file_changed() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    folder.refresh(1, 0)?;
    let first = folder.generation()?;
    assert_eq!(folder.repositories()?, Repositories::new(), "no known root");
    assert_eq!(
        folder.reported()?,
        None,
        "never examined, which is no claim"
    );

    folder.catalog(&[(0x0a, &folder.root)])?;
    folder.refresh(2, 0)?;
    assert_eq!(folder.generation()?, first + 1, "the first empty roster");
    let none = Repositories::from([(id(0x0a), vec![])]);
    assert_eq!(folder.repositories()?, none);
    assert_eq!(
        folder.omitted()?,
        BTreeMap::from([(id(0x0a), OmittedFiles::default())])
    );
    assert_eq!(folder.reported()?, Some(json!({"files":0,"formats":[]})));

    folder.refresh(3, 0)?;
    assert_eq!(folder.generation()?, first + 1, "nothing differs");

    folder.mark_repository("apps/payments")?;
    folder.refresh(4, 0)?;
    assert_eq!(folder.generation()?, first + 2);
    let payments = Repositories::from([(id(0x0a), vec!["apps/payments".to_owned()])]);
    assert_eq!(folder.repositories()?, payments);

    // Another kind of marker in the same folder.
    let marker = folder.root.join("apps/payments/.git");
    std::fs::remove_dir_all(&marker)?;
    std::fs::write(&marker, "gitdir: ../../elsewhere/payments\n")?;
    folder.refresh(5, 0)?;
    assert_eq!(folder.generation()?, first + 3);
    let stored = folder.kernel.current_reader()?.source_boundaries()?;
    assert_eq!(
        stored[&id(0x0a)].repositories[0].evidence,
        RepositoryEvidence::GitMarkerFile
    );
    let raw = folder.kernel.store.plain_read()?.stored_examinations()?;
    assert!(
        raw.values()
            .all(|body| !String::from_utf8_lossy(body).contains("elsewhere")),
        "the marker's target is never stored"
    );

    std::fs::remove_file(&marker)?;
    folder.refresh(6, 0)?;
    assert_eq!(folder.generation()?, first + 4);
    assert_eq!(folder.repositories()?, none);

    write(folder.root.join("policies/travel.pdf"), b"%PDF-1.7\n\0")?;
    folder.refresh(7, 0)?;
    assert_eq!(folder.generation()?, first + 5);
    assert_eq!(folder.files()?, ["a.txt"]);
    assert_eq!(
        folder.reported()?,
        Some(json!({"files":1,"formats":[
            {"extension":"pdf","files":1,"paths":["policies/travel.pdf"]}
        ]}))
    );

    // An automatic scan follows the same rule.
    folder.mark_repository("apps/payments")?;
    folder.kernel.index_service_sources()?;
    assert_eq!(folder.generation()?, first + 6);
    assert_eq!(folder.repositories()?, payments);
    assert_eq!(folder.proof()?.publication, folder.publication()?);
    Ok(())
}

#[test]
fn a_refresh_shows_its_new_roster_at_its_commit_and_not_before() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    folder.catalog(&[(0x0a, &folder.root)])?;
    folder.run(1, 0)?;
    folder.mark_repository("apps/payments")?;
    let before = folder.publication()?;
    let seen = std::rc::Rc::new(std::cell::Cell::new(0));
    let (reader, counted) = (folder.kernel.clone(), seen.clone());
    observing_steps(
        move |step| {
            let read = reader.current_reader()?;
            assert_eq!(crate::current::runtime::revision(read.token()?), before);
            let boundaries = read.source_boundaries()?;
            assert!(boundaries[&id(0x0a)].repositories.is_empty(), "{step:?}");
            counted.set(counted.get() + 1);
            Ok(())
        },
        || folder.run(2, 0),
    )?;
    assert!(seen.get() > 0);
    let payments = Repositories::from([(id(0x0a), vec!["apps/payments".to_owned()])]);
    assert_eq!(folder.repositories()?, payments);
    assert_eq!(folder.generation()?, before.generation + 1);
    Ok(())
}

#[test]
fn a_partial_or_failed_scan_keeps_the_previous_roster() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    folder.mark_repository("apps/payments")?;
    folder.catalog(&[(0x0a, &folder.root)])?;
    folder.run(1, 0)?;
    let payments = Repositories::from([(id(0x0a), vec!["apps/payments".to_owned()])]);
    assert_eq!(folder.repositories()?, payments);

    std::fs::remove_dir_all(folder.root.join("apps"))?;
    std::fs::write(folder.root.join("a.txt"), "alpha again\n")?;
    let before = folder.generation()?;
    folder.kernel.index_paths(&["a.txt".into()])?;
    assert!(folder.generation()? > before, "the file was published");
    assert_eq!(folder.repositories()?, payments);

    let before = folder.selected()?;
    let away = folder.root.with_file_name("away");
    std::fs::rename(&folder.root, &away)?;
    assert!(folder.run(2, 0).is_err());
    std::fs::rename(&away, &folder.root)?;
    assert_eq!(folder.selected()?, before);
    assert_eq!(folder.repositories()?, payments);

    folder.run(3, 0)?;
    let none = Repositories::from([(id(0x0a), vec![])]);
    assert_eq!(folder.repositories()?, none);
    Ok(())
}

#[test]
fn a_removed_source_root_loses_its_roster_and_an_unmatched_one_never_gets_any() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let docs = folder.root.with_file_name("docs");
    write(docs.join("plan.pdf"), b"%PDF-1.7\n\0")?;
    write(docs.join("b.txt"), b"beta\n")?;
    let docs = docs.canonicalize()?;
    folder.kernel.add_root("docs", &docs)?;

    // The catalog does not name the second folder at its present path.
    let moved = docs.with_file_name("docs-before");
    folder.catalog(&[(0x0a, &folder.root), (0x0b, &moved)])?;
    folder.run(1, 0)?;
    let known = |folder: &Folder| -> Result<Vec<SourceRootId>> {
        let roots: Vec<_> = folder.omitted()?.into_keys().collect();
        let listed: Vec<_> = folder.repositories()?.into_keys().collect();
        assert_eq!(listed, roots);
        Ok(roots)
    };
    assert_eq!(known(&folder)?, [id(0x0a)]);
    assert_eq!(
        folder.reported()?,
        Some(json!({"files":0,"formats":[],"unexamined_roots":1}))
    );

    folder.catalog(&[(0x0a, &folder.root), (0x0b, &docs)])?;
    folder.run(2, 0)?;
    assert_eq!(known(&folder)?, [id(0x0a), id(0x0b)]);
    assert_eq!(
        folder.reported()?,
        Some(json!({"files":1,"formats":[
            {"extension":"pdf","files":1,"paths":["@docs/plan.pdf"]}
        ]}))
    );

    // Saved before any scan publishes it: the selected publication still has
    // the folder, so neither status view reports on it, and its stored
    // examinations wait for the next scan.
    let published = folder.generation()?;
    folder.kernel.remove_root("docs")?;
    assert_eq!(
        folder.generation()?,
        published,
        "prior publication selected"
    );
    assert_eq!(folder.reported()?, None);
    assert_eq!(known(&folder)?, [id(0x0a), id(0x0b)]);
    folder.catalog(&[(0x0a, &folder.root)])?;
    folder.run(3, 0)?;
    assert_eq!(known(&folder)?, [id(0x0a)]);
    let keys = folder.kernel.store.plain_read()?.stored_examinations()?;
    assert_eq!(
        keys.into_keys().collect::<Vec<_>>(),
        [
            "omitted-files/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
            "repository-boundaries/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
        ]
    );
    Ok(())
}

/// The folder's own exclusions hide a file from every reply, also between the
/// moment they are applied and the next complete scan. They also make the rules
/// of a linked repository necessary, so that branch is left out and named.
#[test]
fn exclusions_hide_stored_paths_at_once_and_a_withheld_branch_is_named() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    for path in ["docs/travel.pdf", "private/pay.pdf", "vendor/lib/lib.pdf"] {
        write(folder.root.join(path), b"%PDF-1.7\n\0")?;
    }
    write(
        folder.root.join("vendor/lib/.git"),
        b"gitdir: ../../elsewhere\n",
    )?;
    folder.catalog(&[(0x0a, &folder.root)])?;
    folder.run(1, 0)?;
    assert_eq!(
        folder.reported()?,
        Some(json!({"files":3,"formats":[{"extension":"pdf","files":3,
            "paths":["docs/travel.pdf","private/pay.pdf","vendor/lib/lib.pdf"]}]}))
    );

    let policy = SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: IndexId::from_identity(Incarnation::from_bytes([11; 16])),
        owner_binding: folder.identity.project,
        namespace: "collections-1.4".into(),
        collection: "fresh".into(),
        epoch: CatalogRevision::INITIAL,
        roots: vec![SourceRoot {
            id: id(0x0a),
            canonical_path: text(&folder.root)?,
            aliases: vec![],
            owner: true,
        }],
        positive_includes: None,
        denies: vec![DenyRule {
            source_root_id: id(0x0a),
            kind: PathScope::Subtree,
            path: "private".into(),
            rule_id: DenyId::from_identity(Incarnation::from_bytes([13; 16])),
            reason: DenyReason::Trim,
            created_epoch: CatalogRevision::INITIAL,
            size: None,
        }],
        generated_files: None,
    };
    let bound = folder
        .kernel
        .with_expected_source_policy(Some(policy.clone()))?;
    bound.apply_source_policy(&policy, Incarnation::from_bytes([14; 16]))?;
    assert_eq!(
        folder.reported()?,
        None,
        "nothing describes these rules yet"
    );

    folder.run(2, 0)?;
    assert_eq!(
        folder.reported()?,
        Some(json!({"files":1,
            "formats":[{"extension":"pdf","files":1,"paths":["docs/travel.pdf"]}],
            "withheld_folders":["vendor/lib"]}))
    );
    let gaps = folder.kernel.current_reader()?.source_boundaries()?[&id(0x0a)]
        .gaps
        .clone();
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].path, "vendor/lib");
    assert_eq!(gaps[0].reason, BoundaryGapReason::IgnoreRulesUnavailable);

    // The branch returns with a full scan after its marker is gone.
    std::fs::remove_file(folder.root.join("vendor/lib/.git"))?;
    folder.run(3, 0)?;
    assert_eq!(
        folder.reported()?,
        Some(json!({"files":2,"formats":[{"extension":"pdf","files":2,
            "paths":["docs/travel.pdf","vendor/lib/lib.pdf"]}]}))
    );
    Ok(())
}

#[test]
fn only_a_caller_who_reads_the_whole_folder_learns_what_it_leaves_out() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    write(folder.root.join("public/b.txt"), b"beta\n")?;
    write(folder.root.join("other/secret.pdf"), b"%PDF-1.7\n\0")?;
    let mut authority = crate::scoped_reads::tests::fixture(&folder.kernel.root_id());
    authority.backing = folder.identity.project;
    // This authority names its one root with the same ID as the catalog does.
    folder.catalog(&[(3, &folder.root)])?;
    folder.run(1, 0)?;
    let whole = folder.kernel.with_selection_reads(authority.clone())?;
    assert_eq!(
        whole.status_summary()?["omissions"],
        json!({"files":1,"formats":[
            {"extension":"pdf","files":1,"paths":["other/secret.pdf"]}
        ]})
    );
    authority.arms[0].1.include.at.path = "public".into();
    let part = folder.kernel.with_selection_reads(authority)?;
    match part.status_summary() {
        Ok(status) => assert!(!status.to_string().contains("secret"), "{status}"),
        Err(error) => assert!(!format!("{error:#}").contains("secret"), "{error:#}"),
    }
    Ok(())
}

/// An imported analysis describes files. A scan that found no changed file must
/// not drop it.
#[test]
fn a_new_roster_alone_keeps_an_imported_analysis() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    folder.run(1, 0)?;
    // SHA-256 of "alpha\n".
    const ALPHA: &str = "b6a98d9ce9a2d9149288fa3df42d377c3e42737afdcdaf714e33c0a100b51060";
    let analysis = json!({
        "manifest": {
            "version": 1, "root": folder.kernel.root_id(), "collection": "fresh",
            "extractor_version": "fixture", "source_hashes": {"a.txt": ALPHA},
            "build_inputs": {"a.txt": ALPHA}, "producer": "fixture",
            "producer_version": "1", "index_sha256": null
        },
        "facts": [], "relationships": []
    });
    {
        let store = &folder.kernel.store;
        let lock = store.lock()?;
        store.plain_writer(&lock)?.publish(PlainPublication {
            changes: vec![],
            resources: vec![PlainResource {
                key: "analysis".into(),
                body: Some(serde_json::to_vec(&analysis)?),
            }],
            configuration: None,
            recount: false,
        })?;
    }
    let held = || -> Result<bool> {
        let read = folder.kernel.store.plain_read()?;
        Ok(read.resource("analysis")?.is_some())
    };
    assert!(held()?);
    folder.catalog(&[(0x0a, &folder.root)])?;
    let before = folder.generation()?;
    folder.run(2, 0)?;
    assert_eq!(folder.generation()?, before + 1);
    assert_eq!(folder.repositories()?.len(), 1);
    assert!(held()?);

    std::fs::write(folder.root.join("b.txt"), "beta\n")?;
    folder.run(3, 0)?;
    assert!(!held()?);
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! Every expected roster and report below is written by hand from the fixture.
use super::*;
use crate::adapters::profile::{RuleMatch, SelectionRule};
use airk_core::{
    Snapshot,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    omitted_files::OmittedFormat,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourceRoot},
};
use std::collections::BTreeSet;

const TARGET: &str = "../../private-store/worktrees/one";

struct Tree {
    _temp: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
}

impl Tree {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let (root, data) = (base.join("source"), base.join("data"));
        fs::create_dir(&root)?;
        fs::create_dir(&data)?;
        Ok(Self {
            _temp: temp,
            root,
            data,
        })
    }

    fn file(&self, path: &str, content: impl AsRef<[u8]>) -> Result<()> {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().context("fixture parent")?)?;
        fs::write(path, content)?;
        Ok(())
    }

    /// A plain Git directory.
    fn repository(&self, path: &str) -> Result<()> {
        self.file(
            format!("{path}/.git/HEAD").trim_start_matches('/'),
            "ref: refs/heads/main\n",
        )
    }

    /// The marker file that worktrees and submodules use.
    fn marker(&self, path: &str, content: impl AsRef<[u8]>) -> Result<()> {
        self.file(&format!("{path}/.git"), content)
    }

    /// Permanent exclusions, as the owner of an index sets them.
    fn excluding(&self, paths: &[&str]) -> SourcePolicy {
        let id = SourceRootId::from_identity(Incarnation::from_bytes([1; 16]));
        SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
            owner_binding: Sha256Digest::from_bytes([3; 32]),
            namespace: "collections-1.4".into(),
            collection: "fixture".into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id,
                canonical_path: self.root.to_str().expect("UTF-8 fixture").into(),
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: paths
                .iter()
                .zip(4..)
                .map(|(path, number)| DenyRule {
                    source_root_id: id,
                    kind: PathScope::Subtree,
                    path: (*path).into(),
                    rule_id: DenyId::from_identity(Incarnation::from_bytes([number; 16])),
                    reason: DenyReason::Trim,
                    created_epoch: CatalogRevision::INITIAL,
                })
                .collect(),
        }
    }

    fn scan(&self, policy: Option<&SourcePolicy>) -> Result<Scanned> {
        self.scan_paths(policy, &BTreeMap::new(), None)
    }

    fn scan_paths(
        &self,
        policy: Option<&SourcePolicy>,
        roots: &BTreeMap<String, String>,
        paths: Option<&BTreeSet<String>>,
    ) -> Result<Scanned> {
        self.scan_within(crate::ScanLimits::default(), vec![], policy, roots, paths)
    }

    fn scan_within(
        &self,
        limits: crate::ScanLimits,
        rules: Vec<SelectionRule>,
        policy: Option<&SourcePolicy>,
        roots: &BTreeMap<String, String>,
        paths: Option<&BTreeSet<String>>,
    ) -> Result<Scanned> {
        let mut previous = Snapshot::empty(self.root.to_string_lossy().into_owned());
        previous.roots = roots.clone();
        let (snapshot, report, observation) = crate::scan_payloads_with_execution_source_policy(
            &self.root,
            &self.data,
            &previous,
            roots,
            limits,
            &crate::adapters::profile::ExtractionPolicy {
                retained_profile: None,
                legacy_fallback_detail: None,
                detail: None,
                version: if rules.is_empty() { 1 } else { 2 },
                rules,
            },
            false,
            crate::ExtractionExecution::default(),
            paths,
            policy,
            |_| Ok(None),
            |_, artifact, _, _| Ok(artifact.clone()),
        )?;
        Ok(Scanned {
            indexed: snapshot.artifacts.into_keys().collect(),
            skipped: report
                .skipped
                .into_iter()
                .map(|file| (file.path, file.code.unwrap_or_default()))
                .collect(),
            examined: observation.examined,
            read: observation.usage.source_read_bytes,
        })
    }

    fn preview(&self, policy: Option<&SourcePolicy>, entries: usize) -> Result<SourcePreview> {
        preview(
            &self.root,
            &self.data,
            policy,
            PreviewLimits {
                entries,
                duration: Duration::from_secs(60),
            },
            &|| Ok(()),
        )
    }
}

struct Scanned {
    indexed: Vec<String>,
    skipped: Vec<(String, String)>,
    examined: BTreeMap<String, SourceExamination>,
    read: usize,
}

impl Scanned {
    fn boundaries(&self) -> &SourceBoundaries {
        &self.examined[""].boundaries
    }
}

fn repository(path: &str, evidence: RepositoryEvidence) -> RepositoryBoundary {
    RepositoryBoundary {
        path: path.into(),
        evidence,
    }
}

fn gap(path: &str, reason: BoundaryGapReason) -> BoundaryGap {
    BoundaryGap {
        path: path.into(),
        reason,
    }
}

use BoundaryGapReason::{IgnoreRulesUnavailable, MarkerAlias, MarkerInvalid, MarkerUnreadable};
use RepositoryEvidence::{GitDirectory, GitMarkerFile};

/// The defect that this module fixes: one nested worktree ended the whole scan
/// of any folder with an index exclusion.
#[test]
fn a_nested_worktree_under_an_index_exclusion_withholds_only_its_branch() -> Result<()> {
    for marker in [format!("gitdir: {TARGET}\n"), "not a marker\n".into()] {
        let tree = Tree::new()?;
        tree.file("a-first/one.md", "First sibling.\n")?;
        tree.file("private/secret.md", "Excluded by the owner.\n")?;
        tree.marker("nested/worktree", &marker)?;
        tree.file("nested/worktree/hidden.md", "Withheld.\n")?;
        tree.file("nested/worktree/deep/also.md", "Withheld.\n")?;
        tree.file("nested/worktree/deep/report.pdf", "Withheld.\n")?;
        tree.file("nested/near.md", "Beside the worktree.\n")?;
        tree.file("z-last/two.md", "Last sibling.\n")?;
        tree.file("z-last/.gitignore", "ignored.md\n")?;
        tree.file("z-last/ignored.md", "Its own rules still apply.\n")?;
        let policy = tree.excluding(&["private"]);

        let scanned = tree.scan(Some(&policy))?;
        assert_eq!(
            scanned.indexed,
            [
                "a-first/one.md",
                "nested/near.md",
                "z-last/.gitignore",
                "z-last/two.md"
            ]
        );
        assert_eq!(
            scanned.skipped,
            [("nested/worktree".into(), "ignore_rules_unavailable".into())]
        );
        assert_eq!(
            scanned.boundaries(),
            &SourceBoundaries {
                repositories: vec![],
                gaps: vec![gap("nested/worktree", IgnoreRulesUnavailable)],
                unlocalized: None,
            }
        );
        assert_eq!(scanned.examined[""].omitted, OmittedFiles::default());
    }
    Ok(())
}

#[test]
fn a_nested_submodule_and_a_shared_git_directory_are_withheld_the_same_way() -> Result<()> {
    let tree = Tree::new()?;
    tree.repository("")?;
    tree.marker("vendor/library", "gitdir: ../../.git/modules/library\n")?;
    tree.file("vendor/library/lib.md", "Withheld.\n")?;
    tree.repository("linked")?;
    tree.file("linked/.git/commondir", "../elsewhere\n")?;
    tree.file("linked/readme.md", "Withheld.\n")?;
    tree.repository("plain")?;
    tree.file("plain/readme.md", "Indexed.\n")?;
    tree.file("private/secret.md", "Excluded by the owner.\n")?;

    let scanned = tree.scan(Some(&tree.excluding(&["private"])))?;
    assert_eq!(scanned.indexed, ["plain/readme.md"]);
    assert_eq!(
        scanned.boundaries(),
        &SourceBoundaries {
            repositories: vec![
                repository("", GitDirectory),
                repository("plain", GitDirectory)
            ],
            gaps: vec![
                gap("linked", IgnoreRulesUnavailable),
                gap("vendor/library", IgnoreRulesUnavailable),
            ],
            unlocalized: None,
        }
    );
    Ok(())
}

#[test]
fn the_root_s_own_marker_still_fails_a_restricted_scan() -> Result<()> {
    let tree = Tree::new()?;
    tree.marker(".", format!("gitdir: {TARGET}\n"))?;
    tree.file("one.md", "Source.\n")?;
    tree.file("private/secret.md", "Excluded by the owner.\n")?;
    let policy = tree.excluding(&["private"]);
    for error in [
        tree.scan(Some(&policy)).err(),
        tree.preview(Some(&policy), 1000).err(),
    ] {
        let error = format!("{:#}", error.expect("the root's rules govern every path"));
        assert!(error.contains("ignore_control_git_reference"), "{error}");
        assert!(!error.contains("private-store"), "{error}");
    }
    Ok(())
}

/// A failure in rules that were partly read keeps its old meaning.
#[test]
fn an_unreadable_rule_file_in_a_branch_still_fails_the_scan() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("nested/.ignore", [0xff])?;
    tree.file("nested/one.md", "Source.\n")?;
    tree.file("private/secret.md", "Excluded by the owner.\n")?;
    let error = tree
        .scan(Some(&tree.excluding(&["private"])))
        .err()
        .context("invalid nested rules must refuse")?;
    assert!(format!("{error:#}").contains("ignore_control_encoding"));
    Ok(())
}

#[test]
fn watching_verification_and_coverage_agree_about_a_withheld_branch() -> Result<()> {
    use crate::source_scope::{DirectoryIgnore, SelectedSourcePolicy};
    let tree = Tree::new()?;
    tree.marker("nested", format!("gitdir: {TARGET}\n"))?;
    tree.file("nested/hidden.md", "Withheld.\n")?;
    tree.file("other/open.md", "Indexed.\n")?;
    tree.file("private/secret.md", "Excluded by the owner.\n")?;
    let policy = tree.excluding(&["private"]);

    let mut watch = DirectoryIgnore::with_source_policy(&tree.root, Some(&policy))?;
    assert!(watch.ignored(&tree.root.join("nested"))?);
    assert!(watch.ignored(&tree.root.join("nested/hidden.md"))?);
    assert!(!watch.ignored(&tree.root.join("other"))?);

    let mut selected =
        SelectedSourcePolicy::with_source_policy(&tree.root, &tree.data, Some(&policy))?;
    assert!(selected.allows("nested/hidden.md").is_err());
    assert!(selected.allows("other/open.md")?);

    let inventory = crate::inventory::scan_roots_with_source_policy(
        &tree.root,
        &tree.data,
        &Snapshot::empty(tree.root.to_string_lossy().into_owned()),
        &BTreeMap::new(),
        None,
        crate::inventory::InventoryLimits::default(),
        crate::inventory::InventoryPolicy {
            scan_limits: crate::ScanLimits::default(),
            source_policy: Some(&policy),
            checkpoint: &|| Ok(()),
        },
    )?;
    assert!(inventory.complete);
    assert_eq!((inventory.excluded, inventory.unreadable), (1, 0));
    assert_eq!(
        inventory.entries.into_keys().collect::<Vec<_>>(),
        ["other/open.md"]
    );
    Ok(())
}

/// The real baseline and settlement walks, with the write folder above, at and
/// below the withheld branch.
#[test]
fn the_change_witness_stops_at_a_withheld_branch_and_counts_it_once() -> Result<()> {
    use crate::change_witness::{Baseline, WitnessFolder, WitnessLimits};
    use airk_core::workbench_records::{CoverageLimit, WorkspaceChangeKind};
    // The new file is inside only the first write folder. It is counted as
    // unlisted, because the baseline did not see everything.
    for (write_folder, files, changed, ignored, unlisted) in [
        ("", 2, vec!["z-last/two.md"], 1, 1),
        ("nested", 0, vec![], 0, 0),
        ("nested/deep", 0, vec![], 0, 0),
    ] {
        let tree = Tree::new()?;
        tree.marker("nested", format!("gitdir: {TARGET}\n"))?;
        tree.file("nested/.env", "TOKEN=one\n")?;
        tree.file("nested/hidden.md", "Withheld.\n")?;
        tree.file("nested/deep/also.md", "Withheld.\n")?;
        tree.file("a-first/one.md", "Unchanged.\n")?;
        tree.file("private/secret.md", "Excluded by the owner.\n")?;
        tree.file("z-last/two.md", "Before.\n")?;
        let mut baseline = Baseline::take(
            WitnessFolder {
                source_root: tree.root.clone(),
                write_folder: write_folder.into(),
                data_dir: Some(tree.data.clone()),
                policy: Some(tree.excluding(&["private"])),
            },
            WitnessLimits::default(),
            std::time::SystemTime::now(),
        )?;
        assert_eq!(baseline.files(), files, "{write_folder}");
        for path in [
            "nested/.env",
            "nested/hidden.md",
            "nested/deep/also.md",
            "z-last/two.md",
            "z-last/new.md",
        ] {
            tree.file(path, "Changed by the agent.\n")?;
        }
        let settled = baseline.settle()?;
        assert_eq!(
            settled
                .changes
                .iter()
                .map(|change| (change.path.as_str(), change.change))
                .collect::<Vec<_>>(),
            changed
                .into_iter()
                .map(|path| (path, WorkspaceChangeKind::Modified))
                .collect::<Vec<_>>(),
            "{write_folder}"
        );
        assert_eq!(
            (settled.unreadable, settled.ignored, settled.unlisted),
            (1, ignored, unlisted),
            "{write_folder}"
        );
        assert_eq!(settled.added, 0, "{write_folder}");
        assert_eq!(
            settled.limits.into_iter().collect::<Vec<_>>(),
            [CoverageLimit::Unreadable],
            "{write_folder}"
        );
    }
    Ok(())
}

/// The marker appears after the baseline recorded files in the branch.
#[test]
fn a_branch_withheld_only_at_settlement_is_not_searched_for_its_earlier_files() -> Result<()> {
    use crate::change_witness::{Baseline, WitnessFolder, WitnessLimits};
    use airk_core::workbench_records::{CoverageLimit, WorkspaceChangeKind};
    let tree = Tree::new()?;
    tree.file("nested/kept.md", "Still there.\n")?;
    tree.file("nested/deep/gone.md", "Removed later.\n")?;
    tree.file("other/deleted.md", "Removed later.\n")?;
    tree.file("other/open.md", "Unchanged.\n")?;
    let mut baseline = Baseline::take(
        WitnessFolder {
            source_root: tree.root.clone(),
            write_folder: PathBuf::new(),
            data_dir: Some(tree.data.clone()),
            policy: Some(tree.excluding(&["private"])),
        },
        WitnessLimits::default(),
        std::time::SystemTime::now(),
    )?;
    assert_eq!(baseline.files(), 4);
    tree.marker("nested", format!("gitdir: {TARGET}\n"))?;
    fs::remove_file(tree.root.join("nested/deep/gone.md"))?;
    fs::remove_file(tree.root.join("other/deleted.md"))?;

    let settled = baseline.settle()?;
    assert_eq!(
        settled
            .changes
            .iter()
            .map(|change| (change.path.as_str(), change.change))
            .collect::<Vec<_>>(),
        [("other/deleted.md", WorkspaceChangeKind::Removed)]
    );
    assert_eq!(
        (settled.unreadable, settled.ignored, settled.unlisted),
        (1, 0, 0)
    );
    assert_eq!(
        settled.limits.into_iter().collect::<Vec<_>>(),
        [CoverageLimit::Unreadable]
    );
    Ok(())
}

#[test]
fn repositories_are_found_at_the_root_in_deep_folders_and_inside_each_other() -> Result<()> {
    let tree = Tree::new()?;
    tree.repository("")?;
    tree.file("one.md", "Source.\n")?;
    tree.repository("apps/group/payments")?;
    tree.file("apps/group/payments/pay.md", "Source.\n")?;
    tree.repository("apps/group/payments/examples/demo")?;
    tree.file("apps/group/payments/examples/demo/demo.md", "Source.\n")?;
    tree.marker("apps/tree", format!("gitdir: {TARGET}\r\n"))?;
    tree.file("apps/tree/tree.md", "Source.\n")?;
    tree.marker("apps/module", "gitdir: ../../.git/modules/module")?;
    tree.file(
        "apps/group/payments-notes/plain.md",
        "An ordinary folder.\n",
    )?;

    let expected = SourceBoundaries {
        repositories: vec![
            repository("", GitDirectory),
            repository("apps/group/payments", GitDirectory),
            repository("apps/group/payments/examples/demo", GitDirectory),
            repository("apps/module", GitMarkerFile),
            repository("apps/tree", GitMarkerFile),
        ],
        gaps: vec![],
        unlocalized: None,
    };
    let scanned = tree.scan(None)?;
    assert_eq!(scanned.boundaries(), &expected);
    assert_eq!(
        scanned.indexed,
        [
            "apps/group/payments-notes/plain.md",
            "apps/group/payments/examples/demo/demo.md",
            "apps/group/payments/pay.md",
            "apps/tree/tree.md",
            "one.md",
        ]
    );
    let preview = tree.preview(None, 1000)?;
    assert!(preview.complete);
    assert_eq!(preview.boundaries, Some(expected));
    // No part of any marker's target leaves the probe.
    let stored = serde_json::to_string(&scanned.examined)?;
    for part in ["private-store", "gitdir", "modules", "refs/heads"] {
        assert!(!stored.contains(part), "{stored}");
    }
    Ok(())
}

#[test]
fn a_root_without_a_repository_is_examined_and_empty() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("notes/plain.md", "An ordinary folder.\n")?;
    let scanned = tree.scan(None)?;
    assert_eq!(scanned.boundaries(), &SourceBoundaries::default());
    assert_eq!(
        serde_json::to_string(scanned.boundaries())?,
        r#"{"repositories":[]}"#
    );
    Ok(())
}

#[test]
fn excluded_and_ignored_repositories_leave_no_trace() -> Result<()> {
    let tree = Tree::new()?;
    tree.file(".airkignore", "ignored/\n")?;
    tree.repository("ignored/inner")?;
    tree.file("ignored/inner/plan.pdf", "Hidden by an ignore rule.\n")?;
    tree.repository("node_modules/package")?;
    tree.repository("private/vault")?;
    tree.file("private/vault/secret.pdf", "Excluded by the owner.\n")?;
    tree.repository("open")?;
    tree.file("open/readme.md", "Source.\n")?;

    let scanned = tree.scan(Some(&tree.excluding(&["private"])))?;
    assert_eq!(
        scanned.boundaries(),
        &SourceBoundaries {
            repositories: vec![repository("open", GitDirectory)],
            gaps: vec![],
            unlocalized: None,
        }
    );
    assert_eq!(scanned.examined[""].omitted, OmittedFiles::default());
    assert!(scanned.skipped.is_empty());
    let preview = tree.preview(Some(&tree.excluding(&["private"])), 1000)?;
    assert_eq!(preview.omitted, OmittedFiles::default());
    Ok(())
}

#[test]
fn a_marker_in_any_other_form_is_a_gap() -> Result<()> {
    let tree = Tree::new()?;
    let longest = format!("gitdir: {}", "x".repeat(4088));
    assert_eq!(longest.len(), 4096);
    for (path, content) in [
        ("longest", longest.clone()),
        ("oversized", format!("{longest}x")),
        ("empty", String::new()),
        ("no-target", "gitdir: \n".into()),
        ("no-space", "gitdir:../one\n".into()),
        ("other-word", "worktree: ../one\n".into()),
        ("second-line", "gitdir: ../one\ngitdir: ../two\n".into()),
        ("nul", "gitdir: ../one\0\n".into()),
        ("with-lf", "gitdir: ../one\n".into()),
        ("with-crlf", "gitdir: ../one\r\n".into()),
        ("blank-line", "gitdir: ../one\n\n".into()),
        ("blank-crlf-line", "gitdir: ../one\r\n\r\n".into()),
        ("lone-cr", "gitdir: ../one\r".into()),
        ("two-crs", "gitdir: ../one\r\r\n".into()),
        ("tab", "gitdir: ../one\ttwo\n".into()),
    ] {
        tree.marker(path, content)?;
    }
    fs::create_dir_all(tree.root.join("headless/.git/objects"))?;
    fs::create_dir_all(tree.root.join("head-folder/.git/HEAD"))?;

    let invalid: Vec<_> = [
        "blank-crlf-line",
        "blank-line",
        "empty",
        "head-folder",
        "headless",
        "lone-cr",
        "no-space",
        "no-target",
        "nul",
        "other-word",
        "oversized",
        "second-line",
        "tab",
        "two-crs",
    ]
    .map(|path| gap(path, MarkerInvalid))
    .into();
    assert_eq!(
        tree.scan(None)?.boundaries(),
        &SourceBoundaries {
            repositories: vec![
                repository("longest", GitMarkerFile),
                repository("with-crlf", GitMarkerFile),
                repository("with-lf", GitMarkerFile),
            ],
            gaps: invalid,
            unlocalized: None,
        }
    );
    Ok(())
}

/// A junction on Windows and a symbolic link elsewhere. Neither needs a
/// privilege.
fn link_directory(link: &Path, target: &Path) -> Result<()> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(windows)]
    {
        let plain = |path: &Path| {
            let text = path.to_str().expect("UTF-8 fixture");
            text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
        };
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(plain(link))
            .arg(plain(target))
            .stdout(std::process::Stdio::null())
            .status()?;
        ensure!(status.success(), "junction creation failed");
    }
    Ok(())
}

#[test]
fn a_linked_marker_is_a_gap_and_is_not_followed() -> Result<()> {
    let tree = Tree::new()?;
    let outside = tree.data.join("outside-git");
    fs::create_dir(&outside)?;
    fs::write(outside.join("HEAD"), "ref: refs/heads/main\n")?;
    fs::create_dir(tree.root.join("linked"))?;
    link_directory(&tree.root.join("linked/.git"), &outside)?;
    assert_eq!(
        tree.scan(None)?.boundaries(),
        &SourceBoundaries {
            repositories: vec![],
            gaps: vec![gap("linked", MarkerAlias)],
            unlocalized: None,
        }
    );
    Ok(())
}

#[test]
fn a_linked_head_is_a_gap_and_is_not_followed() -> Result<()> {
    let tree = Tree::new()?;
    let outside = tree.data.join("outside-head");
    fs::create_dir(&outside)?;
    fs::create_dir_all(tree.root.join("linked/.git"))?;
    link_directory(&tree.root.join("linked/.git/HEAD"), &outside)?;
    assert_eq!(
        tree.scan(None)?.boundaries(),
        &SourceBoundaries {
            repositories: vec![],
            gaps: vec![gap("linked", MarkerAlias)],
            unlocalized: None,
        }
    );
    Ok(())
}

/// A link without a target still shows that the rules are shared.
#[test]
fn a_linked_commondir_withholds_its_branch_even_without_a_target() -> Result<()> {
    let tree = Tree::new()?;
    let (kept, removed) = (tree.data.join("kept"), tree.data.join("removed"));
    for (path, target) in [("kept", &kept), ("removed", &removed)] {
        fs::create_dir(target)?;
        tree.repository(path)?;
        tree.file(&format!("{path}/readme.md"), "Withheld.\n")?;
        link_directory(&tree.root.join(path).join(".git/commondir"), target)?;
    }
    fs::remove_dir(&removed)?;
    tree.repository("z-plain")?;
    tree.file("z-plain/readme.md", "Indexed.\n")?;

    let scanned = tree.scan(Some(&tree.excluding(&["private"])))?;
    assert_eq!(scanned.indexed, ["z-plain/readme.md"]);
    assert_eq!(
        scanned.boundaries(),
        &SourceBoundaries {
            repositories: vec![repository("z-plain", GitDirectory)],
            gaps: vec![
                gap("kept", IgnoreRulesUnavailable),
                gap("removed", IgnoreRulesUnavailable),
            ],
            unlocalized: None,
        }
    );
    Ok(())
}

#[test]
fn an_unreadable_marker_is_a_gap() -> Result<()> {
    let tree = Tree::new()?;
    tree.marker("locked", format!("gitdir: {TARGET}\n"))?;
    let marker = tree.root.join("locked/.git");
    #[cfg(windows)]
    let _held = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&marker)?
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o000))?;
    }
    // Probe directly. A scan's ordinary ignore adapter opens the same marker for
    // the repository's own exclude file.
    let mut examiner = Examiner::new(&tree.root);
    examiner.directory(&tree.root.join("locked"));
    assert_eq!(
        examiner.take_boundaries().gaps,
        [gap("locked", MarkerUnreadable)]
    );
    Ok(())
}

#[test]
fn each_bound_is_reported_as_unlocalized() -> Result<()> {
    assert_eq!(
        (MAX_REPOSITORIES, MAX_BOUNDARY_GAPS, MAX_BOUNDARY_PATH_BYTES),
        (4096, 256, 1_048_576)
    );
    let tree = Tree::new()?;
    for path in ["aa", "bb", "cc"] {
        tree.repository(path)?;
        tree.marker(&format!("{path}-bad"), "not a marker\n")?;
    }
    let collect = |limits: Limits, paths: &[&str]| {
        let mut examiner = Examiner::with_limits(&tree.root, limits);
        for path in paths {
            examiner.directory(&tree.root.join(path));
        }
        examiner.take_boundaries()
    };
    let ample = Limits::default();
    let repositories = [
        repository("aa", GitDirectory),
        repository("bb", GitDirectory),
        repository("cc", GitDirectory),
    ];

    let two = Limits {
        repositories: 2,
        ..ample
    };
    let within = collect(two, &["aa", "bb"]);
    assert_eq!(within.repositories, repositories[..2]);
    assert_eq!(within.unlocalized, None);
    let beyond = collect(two, &["aa", "bb", "cc"]);
    assert_eq!(beyond.repositories, repositories[..2]);
    assert_eq!(beyond.unlocalized, Some(BoundaryLimit::Repositories));

    let one_gap = Limits { gaps: 1, ..ample };
    let beyond = collect(one_gap, &["aa-bad", "bb-bad", "cc"]);
    assert_eq!(beyond.gaps, [gap("aa-bad", MarkerInvalid)]);
    assert_eq!(beyond.unlocalized, Some(BoundaryLimit::Gaps));
    assert!(beyond.repositories.is_empty());

    // Two paths of two bytes fill the bound exactly.
    let four_bytes = Limits {
        path_bytes: 4,
        ..ample
    };
    assert_eq!(collect(four_bytes, &["aa", "bb"]).unlocalized, None);
    let beyond = collect(four_bytes, &["aa", "bb", "cc"]);
    assert_eq!(beyond.repositories, repositories[..2]);
    assert_eq!(beyond.unlocalized, Some(BoundaryLimit::Bytes));
    Ok(())
}

#[test]
fn no_marker_is_probed_after_a_bound_or_for_a_walk_without_a_roster() -> Result<()> {
    thread_local! {
        static PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    fn counted(directory: &Path) -> Marker {
        PROBES.set(PROBES.get() + 1);
        probe(directory)
    }
    let tree = Tree::new()?;
    for path in ["aa", "bb", "cc", "dd"] {
        tree.repository(path)?;
    }
    let mut examiner = Examiner::with_limits(
        &tree.root,
        Limits {
            repositories: 1,
            ..Limits::default()
        },
    );
    examiner.probe = Some(counted);
    // The second repository does not fit, so the last two are not probed.
    for path in ["aa", "bb", "cc", "dd"] {
        examiner.directory(&tree.root.join(path));
    }
    assert_eq!(PROBES.get(), 2);
    assert_eq!(
        examiner.take_boundaries(),
        SourceBoundaries {
            repositories: vec![repository("aa", GitDirectory)],
            gaps: vec![],
            unlocalized: Some(BoundaryLimit::Repositories),
        }
    );

    // Coverage uses this form.
    let branches = Examiner::branches(&tree.root);
    assert!(lock(&branches).probe.is_none());
    lock(&branches).directory(&tree.root.join("aa"));
    assert_eq!(
        lock(&branches).take_boundaries(),
        SourceBoundaries::default()
    );
    Ok(())
}

#[test]
fn a_path_scoped_scan_leaves_no_examination() -> Result<()> {
    let tree = Tree::new()?;
    tree.repository("nested")?;
    tree.file("nested/one.md", "Source.\n")?;
    tree.file("nested/two.pdf", "%PDF-1.7\n")?;
    let paths = BTreeSet::from(["nested/one.md".to_owned(), "nested/two.pdf".to_owned()]);
    let scanned = tree.scan_paths(None, &BTreeMap::new(), Some(&paths))?;
    assert_eq!(scanned.indexed, ["nested/one.md"]);
    assert!(scanned.examined.is_empty());
    Ok(())
}

fn omitted(rows: &[(&str, u64, &[&str])]) -> OmittedFiles {
    OmittedFiles {
        formats: rows
            .iter()
            .map(|(extension, files, paths)| OmittedFormat {
                extension: (*extension).into(),
                files: *files,
                paths: paths.iter().map(|path| (*path).into()).collect(),
            })
            .collect(),
    }
}

#[test]
fn a_mixed_folder_reports_each_omitted_format_per_root() -> Result<()> {
    const BINARY: &[u8] = &[0xd0, 0xcf, 0x11, 0xe0, 0x00];
    let tree = Tree::new()?;
    tree.file("notes.md", "Indexed.\n")?;
    tree.file("table.csv", "a,b\n1,2\n")?;
    tree.file("policies/Travel.PDF", "%PDF-1.7\n")?;
    tree.file("policies/expenses.pdf", "%PDF-1.7\n")?;
    tree.file("policies/old.doc", BINARY)?;
    tree.file("images/logo.png", BINARY)?;
    tree.file("broken.docx", "not an archive")?;
    // A supported scope name, not a source alias.
    tree.file("@scope/manual.pdf", "%PDF-1.7\n")?;
    // Folders of the primary root that are named like the other root's prefix.
    tree.file("@extra/contract.pdf", "%PDF-1.7\n")?;
    tree.file("@extra/ledger.xls", BINARY)?;
    let extra = tree.root.with_file_name("extra-root");
    fs::create_dir(&extra)?;
    fs::write(extra.join("contract.pdf"), "%PDF-1.7\n")?;
    fs::write(extra.join("readme.md"), "Indexed.\n")?;
    let roots = BTreeMap::from([(
        "extra".to_owned(),
        extra.to_str().context("UTF-8 fixture")?.to_owned(),
    )]);

    let scanned = tree.scan_paths(None, &roots, None)?;
    assert_eq!(
        scanned.indexed,
        ["@extra/readme.md", "notes.md", "table.csv"]
    );
    let pdf: &[&str] = &[
        "@extra/contract.pdf",
        "@scope/manual.pdf",
        "policies/Travel.PDF",
        "policies/expenses.pdf",
    ];
    assert_eq!(
        scanned.examined[""].omitted,
        omitted(&[
            ("doc", 1, &["policies/old.doc"]),
            ("pdf", 4, pdf),
            ("png", 1, &["images/logo.png"]),
            ("xls", 1, &["@extra/ledger.xls"]),
        ])
    );
    assert_eq!(
        scanned.examined["extra"].omitted,
        omitted(&[("pdf", 1, &["contract.pdf"])])
    );
    // Before indexing, only names are known. A picture is not reported yet.
    let preview = tree.preview(None, 1000)?;
    assert_eq!(
        preview.omitted,
        omitted(&[
            ("doc", 1, &["policies/old.doc"]),
            ("pdf", 4, pdf),
            ("xls", 1, &["@extra/ledger.xls"]),
        ])
    );
    Ok(())
}

/// The preview judges a name. The scan judges the contents.
#[test]
fn a_text_file_with_a_document_name_is_indexed_and_not_reported() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("notes.doc", "Plain text.\n")?;
    assert_eq!(
        tree.preview(None, 1000)?.omitted,
        omitted(&[("doc", 1, &["notes.doc"])])
    );
    let scanned = tree.scan(None)?;
    assert_eq!(scanned.indexed, ["notes.doc"]);
    assert_eq!(scanned.examined[""].omitted, OmittedFiles::default());
    Ok(())
}

/// Opening this PDF would exceed the file limit and the whole read budget.
#[test]
fn a_pdf_is_reported_without_being_opened() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("large.pdf", vec![b'x'; 4096])?;
    tree.file("one.md", "Source.\n")?;
    let scanned = tree.scan_within(
        crate::ScanLimits {
            file_bytes: 1024,
            read_bytes: 64,
            ..Default::default()
        },
        vec![],
        None,
        &BTreeMap::new(),
        None,
    )?;
    assert_eq!(scanned.indexed, ["one.md"]);
    assert_eq!(
        scanned.skipped,
        [("large.pdf".into(), "unsupported_format".into())]
    );
    assert_eq!(
        scanned.examined[""].omitted,
        omitted(&[("pdf", 1, &["large.pdf"])])
    );
    Ok(())
}

/// Header configurations are read before the main walk. This one is within the
/// file and configuration limits, and larger than the whole read budget.
#[test]
fn a_pdf_declared_as_a_header_configuration_is_not_opened_either() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("build/flags.pdf", vec![b'x'; 4096])?;
    tree.file("one.txt", "Source.\n")?;
    let scanned = tree.scan_within(
        crate::ScanLimits {
            read_bytes: 64,
            ..Default::default()
        },
        vec![SelectionRule {
            selector: RuleMatch::HeaderContext {
                prefix: String::new(),
                configuration: "build/flags.pdf".into(),
            },
            case_sensitive: true,
            adapter_id: "c".into(),
        }],
        None,
        &BTreeMap::new(),
        None,
    )?;
    assert_eq!(scanned.indexed, ["one.txt"]);
    assert_eq!(
        scanned.skipped,
        [("build/flags.pdf".into(), "unsupported_format".into())]
    );
    // "Source." and its line ending.
    assert_eq!(scanned.read, 8);
    Ok(())
}

#[test]
fn a_binary_file_refused_for_its_size_is_not_a_format_omission() -> Result<()> {
    let tree = Tree::new()?;
    fs::File::create(tree.root.join("disk.img"))?.set_len((32 << 20) + 1)?;
    let scanned = tree.scan(None)?;
    assert_eq!(
        scanned.skipped,
        [("disk.img".into(), "extraction_budget_exceeded".into())]
    );
    assert_eq!(scanned.examined[""].omitted, OmittedFiles::default());
    Ok(())
}

/// Windows and macOS cannot compare a non-ASCII name with another name. That is
/// not an exclusion, so the root must not disappear from a complete scan.
#[test]
fn a_root_that_cannot_be_compared_with_the_policy_ends_the_scan() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("one.md", "Excluded with its whole root.\n")?;
    let extra = tree.root.with_file_name("extra-\u{e9}");
    fs::create_dir(&extra)?;
    fs::write(extra.join("readme.md"), "Source.\n")?;
    let extra = extra.to_str().context("UTF-8 fixture")?.to_owned();
    let mut policy = tree.excluding(&[""]);
    policy.roots.push(SourceRoot {
        id: SourceRootId::from_identity(Incarnation::from_bytes([9; 16])),
        canonical_path: extra.clone(),
        aliases: vec!["extra".into()],
        owner: false,
    });
    let roots = BTreeMap::from([("extra".to_owned(), extra)]);
    let scanned = tree.scan_paths(Some(&policy), &roots, None);
    if cfg!(any(windows, target_os = "macos")) {
        let error = format!("{:#}", scanned.err().context("the scan must refuse")?);
        assert!(error.contains("unicode_name_equivalence"), "{error}");
    } else {
        let scanned = scanned?;
        assert_eq!(scanned.indexed, ["@extra/readme.md"]);
        assert_eq!(scanned.examined.into_keys().collect::<Vec<_>>(), ["extra"]);
    }
    Ok(())
}

#[test]
fn an_unfinished_preview_claims_no_examination() -> Result<()> {
    let tree = Tree::new()?;
    tree.repository("")?;
    tree.file("one.pdf", "%PDF-1.7\n")?;
    // The root entry alone uses the allowance.
    let preview = tree.preview(None, 1)?;
    assert_eq!(preview, SourcePreview::default());
    assert!(!preview.complete);
    Ok(())
}

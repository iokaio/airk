// SPDX-License-Identifier: Apache-2.0
//! Every expected roster and report below is written by hand from the fixture.
use super::*;
use crate::adapters::profile::{RuleMatch, SelectionRule};
use airk_core::{
    Snapshot,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    omitted_files::OmittedFormat,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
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
                    size: None,
                })
                .collect(),
            generated_files: None,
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
        self.preview_with(policy.into(), entries)
    }

    fn preview_with(&self, rules: SourceRules<'_>, entries: usize) -> Result<SourcePreview> {
        let limits = PreviewLimits { entries, ..LIMITS };
        preview(&self.root, &self.data, rules, limits, &|| Ok(()))
    }
}

const LIMITS: PreviewLimits = PreviewLimits {
    entries: 1000,
    duration: Duration::from_secs(60),
    file_bytes: 1024 * 1024,
    path_prefix: 0,
    undecided_bytes: UNDECIDED_BYTES,
};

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
fn an_unqualified_root_marker_still_fails_a_restricted_scan() -> Result<()> {
    let tree = Tree::new()?;
    tree.marker(".", format!("gitdir: {TARGET}\n"))?;
    tree.file("one.md", "Source.\n")?;
    tree.file("private/secret.md", "Excluded by the owner.\n")?;
    let policy = tree.excluding(&["private"]);
    for error in [
        tree.scan(Some(&policy)).err(),
        tree.preview(Some(&policy), 1000).err(),
    ] {
        let error = error.expect("the root's rules govern every path");
        assert_git_failure(&error, crate::GitReferenceFailure::Broken);
        assert!(!error.to_string().contains("private-store"), "{error}");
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

    let mut watch =
        DirectoryIgnore::with_source_policy(&tree.root, Some(&policy), &RememberedFolders::none())?;
    assert!(watch.ignored(&tree.root.join("nested"))?);
    assert!(watch.ignored(&tree.root.join("nested/hidden.md"))?);
    assert!(!watch.ignored(&tree.root.join("other"))?);

    let mut selected = SelectedSourcePolicy::with_source_policy(
        &tree.root,
        &tree.data,
        Some(&policy),
        &RememberedFolders::none(),
    )?;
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
            source_rules: Some(&policy).into(),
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
            text.strip_prefix(r"\\?\")
                .unwrap_or(text)
                .replace('/', r"\")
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
    fn counted(directory: &Path, remembered: &RememberedFolders) -> Marker {
        PROBES.set(PROBES.get() + 1);
        probe(directory, remembered)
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

/// A package folder holds binary files that no scan counts, because it leaves the
/// whole folder out. An unfinished walk judges nothing.
#[test]
fn the_preview_does_not_count_what_a_scan_leaves_out_as_generated() -> Result<()> {
    use airk_core::generated_files::{FolderPlace, GeneratedFilesChoices, GeneratedFilesDefault};
    let tree = Tree::new()?;
    tree.file("venv/pyvenv.cfg", "home = here\n")?;
    for file in ["one.pdf", "two.pdf", "three.py"] {
        tree.file(&format!("venv/Lib/site-packages/{file}"), "%PDF-1.7\n")?;
    }
    tree.file("contract.pdf", "%PDF-1.7\n")?;
    let all = omitted(&[(
        "pdf",
        3,
        &[
            "contract.pdf",
            "venv/Lib/site-packages/one.pdf",
            "venv/Lib/site-packages/two.pdf",
        ],
    )]);
    let own = omitted(&[("pdf", 1, &["contract.pdf"])]);
    fn on(policy: Option<&SourcePolicy>) -> SourceRules<'_> {
        SourceRules {
            policy,
            generated_files: Some(GeneratedFilesDefault::ON),
            remembered: crate::remembered_folders::RememberedFolders::none(),
        }
    }
    let look =
        |rules: SourceRules<'_>, entries| anyhow::Ok(tree.preview_with(rules, entries)?.omitted);
    assert_eq!(look(on(None), 1000)?, own);
    assert_eq!(look(None.into(), 1000)?, all);
    let mut policy = tree.excluding(&["elsewhere"]);
    let packages = FolderPlace::folder("venv/Lib/site-packages");
    let kept = vec![packages.in_root(policy.roots[0].id)];
    for choices in [
        GeneratedFilesChoices::new(false, vec![]),
        GeneratedFilesChoices::new(true, kept),
    ] {
        policy.generated_files = Some(choices);
        assert_eq!(look(on(Some(&policy)), 1000)?, all);
    }
    // The whole tree has 9 entries, with its root and its folders. Without one of
    // them, a PDF with packages beside it can still turn out to be left out.
    let unfinished = tree.preview_with(on(None), 8)?;
    assert!(!unfinished.complete);
    assert!(
        [own, OmittedFiles::default()].contains(&unfinished.omitted),
        "{:?}",
        unfinished.omitted
    );
    Ok(())
}

/// Names that only the end of the walk decides have a bound of their own. Beyond
/// it the look is partial, and it counts nothing that a scan leaves out. Nobody
/// has to wait for the end once nobody wants the answer.
#[test]
fn the_names_that_a_preview_holds_are_bounded_and_the_count_stays_true() -> Result<()> {
    use airk_core::generated_files::GeneratedFilesDefault;
    let tree = Tree::new()?;
    tree.file("contract.pdf", "%PDF-1.7\n")?;
    tree.file("venv/pyvenv.cfg", "home = here\n")?;
    let packages = tree.root.join("venv/Lib/site-packages");
    tree.file("venv/Lib/site-packages/three.py", "pass\n")?;
    tree.file("venv/Lib/site-packages/one.pdf", "%PDF-1.7\n")?;
    tree.file("venv/Lib/site-packages/two.pdf", "%PDF-1.7\n")?;
    tree.file("runs/2026-12-01T10-30-00.123.xls", "sheet")?;
    let outside = tempfile::tempdir()?;
    link_directory(&packages.join("linked"), outside.path())?;
    link_directory(&tree.root.join("linked"), outside.path())?;
    let on = SourceRules {
        policy: None,
        generated_files: Some(GeneratedFilesDefault::ON),
        remembered: crate::remembered_folders::RememberedFolders::none(),
    };
    let look = |rules, undecided_bytes, checkpoint: &dyn Fn() -> Result<()>| {
        let limits = PreviewLimits {
            undecided_bytes,
            ..LIMITS
        };
        preview(&tree.root, &tree.data, rules, limits, checkpoint)
    };
    let own = omitted(&[
        ("pdf", 1, &["contract.pdf"]),
        ("xls", 1, &["runs/2026-12-01T10-30-00.123.xls"]),
    ]);
    // The three names in the packages, and the one that a program could have
    // written, each with two bytes more.
    let needed = 30 + 30 + 29 + 32 + 4 * 2;
    let whole = look(on.clone(), needed, &|| Ok(()))?;
    assert!(whole.complete);
    assert_eq!(whole.omitted, own);
    assert_eq!(whole.skipped_links, 1);
    let partial = look(on.clone(), needed - 1, &|| Ok(()))?;
    assert!(!partial.complete);
    assert!(partial.omitted.files() <= 1 && partial.skipped_links <= 1);
    // With the rule off nothing waits for the end.
    let calls = std::cell::Cell::new(0);
    let off = look(None.into(), 0, &|| {
        calls.set(calls.get() + 1);
        Ok(())
    })?;
    assert!(off.complete);
    assert_eq!((off.omitted.files(), off.skipped_links), (4, 2));
    // The walk itself asks as often as without the rule.
    let left = std::cell::Cell::new(calls.get());
    let abandoned = look(on.clone(), needed, &|| {
        ensure!(left.get() > 0, "nobody waits");
        left.set(left.get() - 1);
        Ok(())
    });
    assert_eq!(abandoned.unwrap_err().to_string(), "nobody waits");
    Ok(())
}

/// In an additional source folder, the alias counts for the length of a path.
#[test]
fn a_preview_counts_no_path_that_is_too_long_for_the_index() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("a.pdf", "%PDF-1.7\n")?;
    tree.file("ab.pdf", "%PDF-1.7\n")?;
    let limits = PreviewLimits {
        path_prefix: 4096 - "a.pdf".len(),
        ..LIMITS
    };
    let seen = preview(&tree.root, &tree.data, None.into(), limits, &|| Ok(()))?;
    assert_eq!(seen.omitted, omitted(&[("pdf", 1, &["a.pdf"])]));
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

fn fixture_git(owner: &Path, directory: &Path, args: &[&str]) -> Result<String> {
    let output = std::process::Command::new("git")
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", owner.join("git-fixture.config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_COUNT", "0")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .args([
            "-c",
            "user.name=AIRK fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "fixture Git command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

/// Both repositories are real, and Git writes the .git marker and its backlink.
fn linked_checkout(submodule: bool, inside: bool) -> Result<Tree> {
    let mut tree = Tree::new()?;
    let owner = tree.root.parent().context("fixture root")?.to_owned();
    let origin = owner.join("origin");
    fs::create_dir(&origin)?;
    fixture_git(&owner, &origin, &["init", "-q"])?;
    fixture_git(
        &owner,
        &origin,
        &["commit", "-q", "--allow-empty", "-m", "Fixture"],
    )?;
    if submodule {
        fixture_git(&owner, &tree.root, &["init", "-q"])?;
        fixture_git(
            &owner,
            &tree.root,
            &["submodule", "add", "../origin", "module"],
        )?;
        tree.root = tree.root.join("module");
    } else {
        fixture_git(
            &owner,
            &origin,
            &["worktree", "add", "--detach", "../source"],
        )?;
    }
    let common = fixture_git(
        &owner,
        &tree.root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let common = Path::new(common.trim());
    fs::create_dir_all(common.join("info"))?;
    fs::write(common.join("info/exclude"), "git-ignored.md\n")?;
    fs::write(
        common.join("private-metadata.md"),
        "Never a source document.\n",
    )?;
    if inside {
        tree.root = tree.root.join("inner");
        fs::create_dir(&tree.root)?;
    }
    tree.file("keep.md", "# Kept source\n")?;
    tree.file("git-ignored.md", "# Git-local exclusion\n")?;
    tree.file("private/secret.md", "Private fixture text.\n".repeat(300))?;
    Ok(tree)
}

#[test]
fn real_git_checkouts_apply_manual_and_automatic_exclusions_at_and_below_the_marker() -> Result<()>
{
    use airk_core::size_exclusions::{AllowedSize, Room, SizeChoice, SizeExclusion, choose};

    for (submodule, inside) in [(false, false), (false, true), (true, false), (true, true)] {
        let tree = linked_checkout(submodule, inside)?;
        let mut policy = tree.excluding(&["private"]);
        let actual = tree
            .scan(Some(&policy))
            .with_context(|| format!("submodule={submodule}, inside={inside}, manual exclusion"))?;
        assert_eq!(
            actual.indexed,
            ["keep.md"],
            "submodule={submodule}, inside={inside}"
        );

        let allowed = AllowedSize {
            source_bytes: 256,
            files: 100,
            extracted_bytes: 1 << 20,
        };
        let sizes = crate::folder_size::measure(
            &crate::folder_size::SizeRequest {
                roots: &[crate::folder_size::SizeRoot {
                    path: tree.root.clone(),
                    alias: None,
                }],
                data_dir: &tree.data,
                source_rules: Default::default(),
                file_bytes: 1 << 20,
                allowed,
                entries: 1_000,
                deadline: std::time::Instant::now() + Duration::from_secs(30),
            },
            &|_| Ok(()),
        )?;
        let SizeChoice::LeaveOut(chosen) = choose(
            &sizes.folders,
            &allowed,
            Room {
                folders: 8,
                storable: &|_| true,
            },
            &|| Ok(()),
        )?
        else {
            anyhow::bail!("the fixture did not need an automatic exclusion");
        };
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].folder.path, "private");
        policy.denies[0].reason = DenyReason::Size;
        policy.denies[0].size = Some(SizeExclusion::of(
            &chosen[0],
            &sizes.folders.total(),
            &allowed,
        ));
        let actual = tree.scan(Some(&policy)).with_context(|| {
            format!("submodule={submodule}, inside={inside}, automatic exclusion")
        })?;
        assert_eq!(
            actual.indexed,
            ["keep.md"],
            "submodule={submodule}, inside={inside}"
        );
    }
    Ok(())
}

#[test]
fn a_worktree_moved_by_git_keeps_its_rules_and_a_broken_marker_refuses() -> Result<()> {
    let mut tree = linked_checkout(false, false)?;
    let owner = tree.root.parent().context("fixture root")?.to_owned();
    fixture_git(
        &owner,
        &owner.join("origin"),
        &["worktree", "move", "../source", "../relocated"],
    )?;
    tree.root = owner.join("relocated");
    let policy = tree.excluding(&["private"]);
    assert_eq!(tree.scan(Some(&policy))?.indexed, ["keep.md"]);

    fs::write(
        tree.root.join(".git"),
        b"gitdir: ../missing/.git/worktrees/relocated\n",
    )?;
    let err = tree
        .scan(Some(&policy))
        .err()
        .context("broken reference accepted")?;
    assert_git_failure(&err, crate::GitReferenceFailure::Broken);
    assert!(!format!("{err:#}").contains("../missing"));
    Ok(())
}

#[test]
fn a_git_moved_submodule_keeps_its_rules_but_a_stale_backlink_is_refused() -> Result<()> {
    let mut tree = linked_checkout(true, false)?;
    let parent = tree
        .root
        .parent()
        .context("submodule parent")?
        .to_path_buf();
    let owner = parent.parent().context("fixture root")?;
    fixture_git(owner, &parent, &["mv", "module", "moved-module"])?;
    tree.root = parent.join("moved-module");
    assert_eq!(
        tree.scan(Some(&tree.excluding(&["private"])))?.indexed,
        ["keep.md"]
    );

    let stale = parent.join("moved-without-git");
    fs::rename(&tree.root, &stale)?;
    tree.root = stale;
    let err = tree
        .scan(Some(&tree.excluding(&["private"])))
        .err()
        .context("stale submodule backlink accepted")?;
    assert_git_failure(&err, crate::GitReferenceFailure::Broken);
    Ok(())
}

#[test]
fn changing_a_linked_checkout_marker_invalidates_its_tracked_controls() -> Result<()> {
    use crate::control_snapshot::{ControlDrift, ControlSnapshot};
    use crate::policy_ignore::{Decision, ProtectedIgnore};
    use std::sync::Arc;

    for submodule in [false, true] {
        let tree = linked_checkout(submodule, true)?;
        let policy = tree.excluding(&["private"]);
        let controls = Arc::new(ControlSnapshot::capture(&RememberedFolders::none()));
        let mut matcher = ProtectedIgnore::tracked(
            &tree.root,
            Some(&policy),
            &RememberedFolders::none(),
            controls.clone(),
        )?;
        assert_eq!(
            matcher.decision(Path::new("git-ignored.md"), false)?,
            Decision::Ignore
        );
        let digest = Sha256Digest::from_bytes([9; 32]);
        let baseline = controls.seal_complete(digest, digest)?;
        ControlSnapshot::revalidate(baseline.clone(), &RememberedFolders::none())?
            .revalidate_inputs()?;
        let checkout = tree.root.parent().context("checkout root")?;
        let git = fixture_git(
            tree._temp.path(),
            checkout,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let exclude = Path::new(git.trim()).join("info/exclude");
        let original = fs::read(&exclude)?;
        fs::write(&exclude, "different.md\n")?;
        let stale = Arc::new(ControlSnapshot::revalidate(
            baseline.clone(),
            &RememberedFolders::none(),
        )?);
        let error =
            ProtectedIgnore::tracked(&tree.root, Some(&policy), &RememberedFolders::none(), stale)
                .err()
                .context("changed linked exclude accepted")?;
        assert_git_failure(&error, crate::GitReferenceFailure::Unreadable);
        assert!(error.is::<ControlDrift>(), "{error:#}");
        fs::write(&exclude, original)?;
        let marker = tree.root.parent().context("checkout root")?.join(".git");
        fs::write(marker, "gitdir: ../unavailable\n")?;
        let error = ControlSnapshot::revalidate(baseline, &RememberedFolders::none())?
            .revalidate_inputs()
            .unwrap_err();
        assert!(error.is::<ControlDrift>(), "{error:#}");
    }
    Ok(())
}

fn assert_git_failure(error: &anyhow::Error, expected: crate::GitReferenceFailure) {
    assert_eq!(
        error.downcast_ref::<crate::GitReferenceFailure>(),
        Some(&expected),
        "{error:#}"
    );
}

fn reference_failure(tree: &Tree, expected: crate::GitReferenceFailure) -> Result<anyhow::Error> {
    let error = tree
        .scan(Some(&tree.excluding(&["private"])))
        .err()
        .context("expected Git control failure")?;
    assert_git_failure(&error, expected);
    Ok(error)
}

fn git_cli_locator(path: &Path) -> Result<String> {
    let text = path.to_str().context("fixture path")?;
    #[cfg(windows)]
    let text = text.strip_prefix(r"\\?\").unwrap_or(text);
    Ok(text.replace('\\', "/"))
}

fn git_directory(owner: &Path, checkout: &Path) -> Result<PathBuf> {
    let git = fixture_git(owner, checkout, &["rev-parse", "--absolute-git-dir"])?;
    Ok(PathBuf::from(git.trim()))
}

fn init_with_commit(owner: &Path, directory: &Path, flags: &[&str]) -> Result<()> {
    let mut args = vec!["init", "-q"];
    args.extend_from_slice(flags);
    fixture_git(owner, directory, &args)?;
    fixture_git(
        owner,
        directory,
        &["commit", "-q", "--allow-empty", "-m", "Fixture"],
    )?;
    Ok(())
}

fn expect_shared_exclude(tree: &Tree) -> Result<()> {
    tree.file("keep.md", "Public fixture.\n")?;
    tree.file("git-ignored.md", "Shared exclude fixture.\n")?;
    tree.file("private/item.md", "Policy exclude fixture.\n")?;
    assert_eq!(
        tree.scan(Some(&tree.excluding(&["private"])))?.indexed,
        ["keep.md"]
    );
    Ok(())
}

#[test]
fn bare_repository_worktrees_use_shared_exclude() -> Result<()> {
    let mut tree = Tree::new()?;
    let owner = tree._temp.path().canonicalize()?;
    let seed = owner.join("seed");
    fs::create_dir(&seed)?;
    init_with_commit(&owner, &seed, &[])?;
    fixture_git(&owner, &seed, &["clone", "--bare", ".", "../project.git"])?;
    let bare = owner.join("project.git");
    fs::write(bare.join("info/exclude"), "git-ignored.md\n")?;
    fixture_git(&owner, &bare, &["worktree", "add", "--detach", "../source"])?;
    expect_shared_exclude(&tree)?;
    tree.root = bare;
    reference_failure(&tree, crate::GitReferenceFailure::Unsupported)?;
    Ok(())
}

#[test]
fn worktrees_inside_git_metadata_keep_their_files_and_shared_exclusions() -> Result<()> {
    use crate::GitReferenceFailure::Unsupported;

    for use_hub in [false, true] {
        let mut tree = Tree::new()?;
        let owner = tree._temp.path().canonicalize()?;
        let seed = owner.join("seed");
        fs::create_dir(&seed)?;
        init_with_commit(&owner, &seed, &[])?;
        let repository = if use_hub {
            let bare = tree.root.join(".bare");
            fixture_git(
                &owner,
                &seed,
                &["clone", "--bare", ".", &git_cli_locator(&bare)?],
            )?;
            tree.marker(".", "gitdir: ./.bare\n")?;
            bare
        } else {
            seed.join(".git")
        };
        let checkout = repository.join("nested/main");
        fs::create_dir_all(checkout.parent().unwrap())?;
        fixture_git(
            &owner,
            &seed,
            &[
                "--git-dir",
                &git_cli_locator(&repository)?,
                "worktree",
                "add",
                "--detach",
                &git_cli_locator(&checkout)?,
            ],
        )?;
        fs::write(repository.join("info/exclude"), "git-ignored.md\n")?;
        fs::write(repository.join(".gitignore"), "keep.md\n")?;
        tree.root = checkout;
        expect_shared_exclude(&tree)?;
        tree.root = tree.root.join("src");
        expect_shared_exclude(&tree)?;
        tree.root = repository;
        reference_failure(&tree, Unsupported)?;
    }
    let mut tree = Tree::new()?;
    tree.repository(".")?;
    tree.file(
        ".git/plain/source.md",
        "This source root lies in Git metadata.\n",
    )?;
    tree.root = tree.root.join(".git/plain");
    reference_failure(&tree, Unsupported)?;
    Ok(())
}

#[test]
fn hub_marker_uses_its_local_bare_directory_and_excludes_its_metadata() -> Result<()> {
    let mut tree = Tree::new()?;
    let hub = tree.root.clone();
    let owner = tree._temp.path();
    let seed = owner.join("seed");
    fs::create_dir(&seed)?;
    init_with_commit(owner, &seed, &[])?;
    fixture_git(owner, &seed, &["clone", "--bare", ".", "../source/.bare"])?;
    tree.marker(".", "gitdir: ./.bare\n")?;
    fs::write(hub.join(".bare/info/exclude"), "git-ignored.md\n")?;
    tree.file(".bare/control.md", "Git metadata fixture.\n")?;
    assert_eq!(
        fixture_git(owner, &hub, &["rev-parse", "--is-bare-repository"])?.trim(),
        "true"
    );
    expect_shared_exclude(&tree)?;
    fixture_git(owner, &hub, &["worktree", "add", "--detach", "branch"])?;
    tree.root = hub.join("branch");
    expect_shared_exclude(&tree)?;
    Ok(())
}

#[test]
fn submodules_inside_real_worktrees_use_their_own_excludes() -> Result<()> {
    let mut tree = linked_checkout(false, false)?;
    let owner = tree._temp.path().canonicalize()?;
    let worktree = tree.root.clone();
    fixture_git(
        &owner,
        &worktree,
        &["submodule", "add", "../origin", "module"],
    )?;
    let module = worktree.join("module");
    let git = git_directory(&owner, &module)?;
    fs::create_dir_all(git.join("info"))?;
    fs::write(git.join("info/exclude"), "git-ignored.md\n")?;
    tree.root = module.clone();
    expect_shared_exclude(&tree)?;

    fixture_git(
        &owner,
        &module,
        &[
            "submodule",
            "add",
            &git_cli_locator(&owner.join("origin"))?,
            "nested",
        ],
    )?;
    tree.root = module.join("nested");
    let nested_git = git_directory(&owner, &tree.root)?;
    fs::create_dir_all(nested_git.join("info"))?;
    fs::write(nested_git.join("info/exclude"), "git-ignored.md\n")?;
    expect_shared_exclude(&tree)?;

    let target = owner.join("module-worktree");
    fixture_git(
        &owner,
        &module,
        &["worktree", "add", "--detach", &git_cli_locator(&target)?],
    )?;
    tree.root = target;
    expect_shared_exclude(&tree)?;
    Ok(())
}

#[test]
fn a_separate_git_directory_and_sparse_submodule_have_unsupported_reasons() -> Result<()> {
    use crate::GitReferenceFailure::Unsupported;
    let tree = Tree::new()?;
    init_with_commit(
        tree._temp.path(),
        &tree.root,
        &["--separate-git-dir", "../separate"],
    )?;
    tree.file("keep.md", "Source.\n")?;
    reference_failure(&tree, Unsupported)?;

    let module = linked_checkout(true, false)?;
    fixture_git(
        module._temp.path(),
        &module.root,
        &["sparse-checkout", "init", "--cone"],
    )?;
    reference_failure(&module, Unsupported)?;
    Ok(())
}

#[test]
fn a_differently_named_unicode_repository_keeps_the_name_policy_reason() -> Result<()> {
    let tree = Tree::new()?;
    let owner = tree._temp.path().canonicalize()?;
    let origin = owner.join("Größe");
    fs::create_dir(&origin)?;
    init_with_commit(&owner, &origin, &[])?;
    fixture_git(
        &owner,
        &origin,
        &["worktree", "add", "--detach", "../source"],
    )?;
    tree.file("keep.md", "Source.\n")?;
    #[cfg(any(windows, target_os = "macos"))]
    {
        let error = reference_failure(&tree, crate::GitReferenceFailure::NameEquivalence)?;
        assert!(format!("{error:#}").contains("unicode_name_equivalence"));
        assert!(!error.to_string().contains("Größe"));
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    assert_eq!(
        tree.scan(Some(&tree.excluding(&["private"])))?.indexed,
        ["keep.md"]
    );
    Ok(())
}

#[test]
fn a_worktree_record_must_link_back_to_its_own_marker() -> Result<()> {
    let tree = linked_checkout(false, false)?;
    let owner = tree._temp.path();
    fixture_git(
        owner,
        &owner.join("origin"),
        &["worktree", "add", "--detach", "../peer"],
    )?;
    let other = git_directory(owner, &owner.join("peer"))?;
    tree.marker(".", format!("gitdir: {}\n", other.display()))?;
    reference_failure(&tree, crate::GitReferenceFailure::Broken)?;
    Ok(())
}

#[test]
fn a_worktree_commondir_must_match_its_record_parent() -> Result<()> {
    let tree = linked_checkout(false, false)?;
    let owner = tree._temp.path();
    let record = git_directory(owner, &tree.root)?;
    let sibling = owner.join("other");
    fs::create_dir(&sibling)?;
    init_with_commit(owner, &sibling, &[])?;
    fs::write(record.join("commondir"), "../../../other/.git\n")?;
    reference_failure(&tree, crate::GitReferenceFailure::Broken)?;
    Ok(())
}

#[test]
fn linked_exclude_read_failure_preserves_the_original_retry_cause() -> Result<()> {
    let tree = linked_checkout(false, false)?;
    let exclude = tree._temp.path().join("origin/.git/info/exclude");
    let guard = crate::inject_in_use(&exclude);
    let error = reference_failure(&tree, crate::GitReferenceFailure::Unreadable)?;
    assert!(error.is::<crate::SourceFileInUse>(), "{error:#}");
    assert!(!error.to_string().contains("origin"));
    drop(guard);
    assert_eq!(
        tree.scan(Some(&tree.excluding(&["private"])))?.indexed,
        ["keep.md"]
    );
    Ok(())
}

#[test]
fn a_submodule_backlink_outside_containing_modules_does_not_prove_the_layout() -> Result<()> {
    let tree = linked_checkout(true, false)?;
    let owner = tree._temp.path();
    let detached = owner.join("detached");
    fs::create_dir(&detached)?;
    fs::write(detached.join("HEAD"), "ref: refs/heads/main\n")?;
    fs::write(
        detached.join("config"),
        "[core]\nworktree = ../source/module\n",
    )?;
    tree.marker(".", "gitdir: ../../detached\n")?;
    reference_failure(&tree, crate::GitReferenceFailure::Unsupported)?;
    Ok(())
}

#[test]
fn valid_nested_worktree_stays_withheld_by_the_enclosing_restricted_walk() -> Result<()> {
    let mut tree = linked_checkout(false, false)?;
    let checkout = tree.root.clone();
    let root = tree._temp.path().join("container");
    fs::create_dir(&root)?;
    fixture_git(
        tree._temp.path(),
        &tree._temp.path().join("origin"),
        &["worktree", "move", "../source", "../container/source"],
    )?;
    tree.root = root.canonicalize()?;
    tree.file("near.md", "Sibling.\n")?;
    assert!(!checkout.exists());
    let scanned = tree.scan(Some(&tree.excluding(&["private"])))?;
    assert_eq!(scanned.indexed, ["near.md"]);
    assert_eq!(
        scanned.skipped,
        [("source".into(), "ignore_rules_unavailable".into())]
    );
    let controls = std::sync::Arc::new(crate::control_snapshot::ControlSnapshot::capture(
        &RememberedFolders::none(),
    ));
    let mut tracked = crate::policy_ignore::ProtectedIgnore::tracked(
        &tree.root,
        Some(&tree.excluding(&["private"])),
        &RememberedFolders::none(),
        controls,
    )?;
    assert!(
        tracked
            .decision(Path::new("source/keep.md"), false)
            .is_err()
    );
    Ok(())
}

#[test]
fn no_exclusion_does_not_apply_shared_linked_rules() -> Result<()> {
    for submodule in [false, true] {
        let tree = linked_checkout(submodule, false)?;
        let unrestricted = tree.excluding(&[]);
        let protected = crate::policy_ignore::ProtectedIgnore::new(
            &tree.root,
            Some(&unrestricted),
            &RememberedFolders::none(),
            &crate::file_checks::Environment::native(),
        );
        assert!(
            protected.is_err(),
            "a protected stand-in must yield to the ordinary walk"
        );
        for scanned in [tree.scan(None)?, tree.scan(Some(&unrestricted))?] {
            assert_eq!(
                scanned.indexed,
                ["git-ignored.md", "keep.md", "private/secret.md"]
            );
        }
    }
    Ok(())
}

#[test]
fn git_head_is_metadata_only_and_commondir_is_not_recursive() -> Result<()> {
    use crate::GitReferenceFailure::{Broken, Unsupported};
    let tree = linked_checkout(false, false)?;
    let common = tree._temp.path().join("origin/.git");
    let head = common.join("HEAD");
    let guard = crate::inject_in_use(&head);
    assert_eq!(
        tree.scan(Some(&tree.excluding(&["private"])))?.indexed,
        ["keep.md"]
    );
    drop(guard);
    fs::remove_file(head)?;
    reference_failure(&tree, Broken)?;
    fs::write(common.join("HEAD"), "ref: refs/heads/main\n")?;
    fs::write(common.join("commondir"), "../other\n")?;
    reference_failure(&tree, Unsupported)?;
    Ok(())
}

#[test]
fn link_markers_larger_than_the_locator_budget_are_refused() -> Result<()> {
    let tree = linked_checkout(false, false)?;
    let marker = fs::read_to_string(tree.root.join(".git"))?;
    let record = git_directory(tree._temp.path(), &tree.root)?;
    // Repeated separators leave Git's locator shape unchanged.
    let prefix = "../origin/.git/worktrees/";
    let name = record.file_name().context("record name")?.to_string_lossy();
    let padding = "/".repeat(64 * 1024 - ("gitdir: ".len() + prefix.len() + name.len() + 1));
    let large = format!("gitdir: {prefix}{padding}{name}\n");
    assert_eq!(large.len(), 64 * 1024);
    tree.marker(".", large)?;
    let error = reference_failure(&tree, crate::GitReferenceFailure::Unsupported)?;
    assert!(format!("{error:#}").contains("ignore_control_budget"));
    tree.marker(".", marker)?;
    assert_eq!(
        tree.scan(Some(&tree.excluding(&["private"])))?.indexed,
        ["keep.md"]
    );
    Ok(())
}

#[test]
fn submodule_backlinks_can_be_quoted() -> Result<()> {
    let tree = linked_checkout(true, false)?;
    let git = git_directory(tree._temp.path(), &tree.root)?;
    let config = git.join("config");
    let original = fs::read_to_string(&config)?;
    let worktree = original
        .lines()
        .find(|line| line.trim_start().starts_with("worktree = "))
        .context("fixture backlink")?;
    let path = worktree
        .split_once('=')
        .context("fixture assignment")?
        .1
        .trim();
    fs::write(
        &config,
        original.replace(worktree, &format!("\tworktree = \"{path}\"")),
    )?;
    fixture_git(tree._temp.path(), &tree.root, &["status", "--porcelain"])?;
    assert_eq!(
        tree.scan(Some(&tree.excluding(&["private"])))?.indexed,
        ["keep.md"]
    );
    Ok(())
}

#[test]
fn redirected_and_invalid_ignore_controls_are_not_used() -> Result<()> {
    use crate::GitReferenceFailure::Unsupported;
    let tree = linked_checkout(false, false)?;
    let info = tree._temp.path().join("origin/.git/info");
    let exclude = info.join("exclude");
    fs::write(&exclude, [0xff])?;
    reference_failure(&tree, Unsupported)?;
    fs::remove_file(&exclude)?;
    fs::create_dir(&exclude)?;
    reference_failure(&tree, Unsupported)?;
    fs::remove_dir(&exclude)?;
    let outside = tree._temp.path().join("rules");
    fs::rename(&info, &outside)?;
    link_directory(&info, &outside)?;
    reference_failure(&tree, Unsupported)?;
    Ok(())
}

#[test]
fn a_git_directory_below_the_marker_must_be_reached_without_links() -> Result<()> {
    let tree = Tree::new()?;
    let owner = tree._temp.path();
    let physical = owner.join("git-data");
    fs::create_dir(&physical)?;
    fs::create_dir(physical.join("metadata"))?;
    fs::write(physical.join("metadata/HEAD"), "ref: refs/heads/main\n")?;
    link_directory(&tree.root.join("linked"), &physical)?;
    tree.marker(".", "gitdir: ./linked/metadata\n")?;
    tree.file("keep.md", "Source.\n")?;
    reference_failure(&tree, crate::GitReferenceFailure::Unsupported)?;
    Ok(())
}

#[test]
fn a_local_git_pointer_requires_a_separate_plain_repository() -> Result<()> {
    use crate::GitReferenceFailure::{Broken, Unsupported};
    let tree = Tree::new()?;
    tree.file("HEAD", "ref: refs/heads/main\n")?;
    tree.marker(".", "gitdir: .\n")?;
    reference_failure(&tree, Unsupported)?;
    tree.marker(".", "gitdir: ./control\n")?;
    fs::create_dir(tree.root.join("control"))?;
    reference_failure(&tree, Broken)?;
    tree.file("control/HEAD", "ref: refs/heads/main\n")?;
    tree.file("control/commondir", "../other\n")?;
    reference_failure(&tree, Unsupported)?;
    Ok(())
}

#[test]
fn a_submodule_needs_plain_containing_and_module_directories() -> Result<()> {
    use crate::GitReferenceFailure::{Broken, Unsupported};
    let tree = linked_checkout(true, false)?;
    let module = git_directory(tree._temp.path(), &tree.root)?;
    let container = module.parent().unwrap().parent().unwrap();
    for directory in [container, module.as_path()] {
        let head = directory.join("HEAD");
        let saved = fs::read(&head)?;
        fs::remove_file(&head)?;
        reference_failure(&tree, Broken)?;
        fs::write(head, saved)?;
    }
    fs::write(
        module.join("config.worktree"),
        "[core]\nworktree = elsewhere\n",
    )?;
    reference_failure(&tree, Unsupported)?;
    Ok(())
}

#[test]
fn absent_worktree_backlinks_are_broken_links() -> Result<()> {
    let tree = linked_checkout(false, false)?;
    let record = git_directory(tree._temp.path(), &tree.root)?;
    for filename in ["gitdir", "commondir"] {
        let file = record.join(filename);
        let saved = fs::read(&file)?;
        fs::remove_file(&file)?;
        reference_failure(&tree, crate::GitReferenceFailure::Broken)?;
        fs::write(file, saved)?;
    }
    Ok(())
}

#[test]
fn a_worktree_with_relative_git_links_applies_its_shared_rules() -> Result<()> {
    let tree = linked_checkout(false, false)?;
    let record = git_directory(tree._temp.path(), &tree.root)?;
    tree.marker(".", "gitdir: ../origin/.git/worktrees/source\n")?;
    fs::write(record.join("gitdir"), "../../../../source/.git\n")?;
    fs::write(record.join("commondir"), "../..\n")?;
    fixture_git(tree._temp.path(), &tree.root, &["status", "--porcelain"])?;
    expect_shared_exclude(&tree)
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_case_only_worktree_rename_keeps_a_valid_backlink() -> Result<()> {
    let mut tree = linked_checkout(false, false)?;
    let owner = tree._temp.path();
    let holding = owner.join("rename-step");
    let upper = owner.join("SOURCE");
    fs::rename(&tree.root, &holding)?;
    fs::rename(holding, &upper)?;
    tree.root = upper.canonicalize()?;
    fixture_git(owner, &tree.root, &["status", "--porcelain"])?;
    expect_shared_exclude(&tree)
}

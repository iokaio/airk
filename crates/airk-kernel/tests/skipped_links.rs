// SPDX-License-Identifier: Apache-2.0
//! Integration tests for #21 (skipped symbolic links and Windows junctions):
//! directory links/junctions, file symlinks (when permitted), broken/dangling
//! links, links pointing outside the root (target unread & unnamed), ignored
//! and permanently excluded links, repeated walks (no double counting), two
//! source roots, path-scoped passes preserving counts, bounded examples with
//! `truncated: true`, restricted agents (zero leak for withheld links, count
//! withheld when admitted links exist), and cleanup when links are removed.
use airk_core::{
    change_map::member::MemberMapAsk,
    evidence_read::{
        EvidenceMember, EvidenceMemberPage, EvidenceMemberReply, MemberOperation, MemberOutput,
        SearchInput,
    },
    evidence_report::CoverageGap,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, QueryProjectId, SourceRootId},
    index_freshness::{SourceObservation, WatchEvidence},
    location_selection::Location,
    location_tree::TreeRoot,
    project_profile::{MemberOverview, ProfileRequest, ProfileWork},
    read_scope::ReadAudience,
    result_page::{MatchMode, ResultFilters, ResultOrder},
    scoped_reads::{
        MemberSelection, ReadArm, SelectionOwnerKind, SelectionScopeRef, SourceDescriptor,
    },
    service::{ProjectBinding, ProjectRegistration, WorkerIdentity},
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use airk_kernel::{Kernel, scoped_reads::SelectionReadAuthority};
use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(120);

fn index_id() -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([0x61; 16]))
}

fn primary() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([0x62; 16]))
}

fn extra_id() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([0x66; 16]))
}

fn at_root(root: SourceRootId, path: &str) -> Location {
    Location {
        index_id: index_id(),
        source_root_id: root,
        path: path.into(),
    }
}

fn at(path: &str) -> Location {
    at_root(primary(), path)
}

struct Workspace {
    root: tempfile::TempDir,
    _data: tempfile::TempDir,
    extra: Option<tempfile::TempDir>,
    owner: Kernel,
    policy: Option<SourcePolicy>,
}

impl Workspace {
    fn new(files: &[(&str, &str)]) -> Result<Self> {
        let root = tempfile::tempdir()?;
        for (path, body) in files {
            let full = root.path().join(path);
            fs::create_dir_all(full.parent().context("parent")?)?;
            fs::write(full, body)?;
        }
        let data = tempfile::tempdir()?;
        let binding = ProjectRegistration::new(
            root.path().canonicalize()?.to_string_lossy().into_owned(),
            data.path().canonicalize()?.to_string_lossy().into_owned(),
            "local".into(),
        )?
        .binding;
        let identity = WorkerIdentity {
            project: binding,
            service: Incarnation::from_bytes([0x63; 16]),
            worker: Incarnation::from_bytes([0x64; 16]),
            fencing_generation: 1,
        };
        let owner =
            Kernel::open_service_collection(root.path(), Some(data.path().into()), "local")?
                .with_service_freshness(identity, std::sync::Arc::new(|| None))?;
        owner.observe_service_freshness(
            identity,
            Some(SourceObservation {
                observed_unix_ms: 1_700_000_000_000,
                watch: WatchEvidence::Off,
                configuration_epoch: 0,
                reading: None,
                pending: false,
                paused: false,
                active: None,
                attempt: None,
            }),
        )?;
        owner.configure_vectors(false)?;
        owner.observe_catalog_sources(vec![SourceDescriptor {
            source_root_id: primary(),
            original_root: owner.root().to_string_lossy().into_owned(),
        }])?;
        Ok(Self {
            root,
            _data: data,
            extra: None,
            owner,
            policy: None,
        })
    }

    fn add_extra_root(&mut self, alias: &str, files: &[(&str, &str)]) -> Result<()> {
        let extra = tempfile::tempdir()?;
        for (path, body) in files {
            let full = extra.path().join(path);
            fs::create_dir_all(full.parent().context("parent")?)?;
            fs::write(full, body)?;
        }
        let extra_path = extra.path().canonicalize()?;
        self.owner.add_root(alias, &extra_path)?;
        self.owner.observe_catalog_sources(vec![
            SourceDescriptor {
                source_root_id: primary(),
                original_root: self.owner.root().to_string_lossy().into_owned(),
            },
            SourceDescriptor {
                source_root_id: extra_id(),
                original_root: extra_path.to_string_lossy().into_owned(),
            },
        ])?;
        self.extra = Some(extra);
        Ok(())
    }

    fn attach_deny(&mut self, denied_prefix: &str) -> Result<()> {
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: index_id(),
            owner_binding: self.binding()?,
            namespace: "collections-1.4".into(),
            collection: self.owner.collection().into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id: primary(),
                canonical_path: self.owner.root().to_string_lossy().into_owned(),
                aliases: Vec::new(),
                owner: true,
            }],
            denies: vec![DenyRule {
                rule_id: DenyId::from_identity(Incarnation::from_bytes([0x69; 16])),
                source_root_id: primary(),
                kind: PathScope::Subtree,
                path: denied_prefix.into(),
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            }],
            positive_includes: None,
            generated_files: None,
        };
        self.owner = self
            .owner
            .with_expected_source_policy(Some(policy.clone()))?;
        self.owner
            .apply_source_policy(&policy, Incarnation::from_bytes([0x6a; 16]))?;
        self.policy = Some(policy);
        Ok(())
    }

    fn binding(&self) -> Result<ProjectBinding> {
        Ok(ProjectRegistration::new(
            self.owner.root().to_string_lossy().into_owned(),
            self.owner.data_dir().to_string_lossy().into_owned(),
            self.owner.collection().to_owned(),
        )?
        .binding)
    }

    fn index(&self) -> Result<()> {
        self.owner.index_service_sources()?;
        Ok(())
    }

    fn member_read(
        &self,
        audience: ReadAudience,
        withheld: &[&str],
        operation: MemberOperation,
    ) -> Result<EvidenceMemberPage> {
        self.member_read_selection(
            audience,
            vec![ReadArm::below(at(""))],
            &[],
            withheld,
            operation,
        )
    }

    fn member_read_selection(
        &self,
        audience: ReadAudience,
        arms: Vec<ReadArm>,
        exclude: &[&str],
        withheld: &[&str],
        operation: MemberOperation,
    ) -> Result<EvidenceMemberPage> {
        let project = QueryProjectId::from_identity(Incarnation::from_bytes([0x11; 16]));
        let agent = audience == ReadAudience::Agent;
        let selection = MemberSelection {
            index_id: index_id(),
            arms,
            exclude: exclude.iter().map(|p| at(p)).collect(),
            withheld: withheld.iter().map(|p| at(p)).collect(),
        };
        let sources = vec![SourceDescriptor {
            source_root_id: primary(),
            original_root: self.owner.root().to_string_lossy().into_owned(),
        }];
        let session = self.owner.with_selection_reads(SelectionReadAuthority {
            schema: SelectionReadAuthority::SCHEMA,
            backing: self.binding()?,
            index_id: index_id(),
            project_ids: vec![project],
            selection: SelectionScopeRef {
                owner: if agent {
                    SelectionOwnerKind::Agent
                } else {
                    SelectionOwnerKind::Window
                },
                grant_nonce: Incarnation::from_bytes([0x10; 16]),
                service_instance: Incarnation::from_bytes([0x12; 16]),
                scope_identity: Sha256Digest::from_bytes([0x13; 32]),
                catalog_revision: CatalogRevision::try_from(5_u64)?,
            },
            arms: selection
                .arms
                .iter()
                .map(|arm| (project, arm.clone()))
                .collect(),
            exclude: selection.exclude.clone(),
            withheld: selection.withheld.clone(),
            availability_revision: agent.then_some(41),
            scope: Sha256Digest::from_bytes([0x14; 32]),
            sources,
            membership_revisions: vec![(project, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: self.policy.as_ref().map_or(0, |p| p.epoch.get()),
            policy_digest: self
                .policy
                .as_ref()
                .map(SourcePolicy::identity)
                .transpose()?,
        })?;
        let member = EvidenceMember {
            audience,
            index_id: index_id(),
            roots: vec![TreeRoot {
                source_root_id: primary(),
                aliases: Vec::new(),
            }],
            selection,
            included: Vec::new(),
            excluded: Vec::new(),
            repositories: Vec::new(),
            refresh: None,
            operation,
        };
        match session.scoped_evidence_member(self.binding()?, &member, Instant::now() + LIMIT)? {
            EvidenceMemberReply::Page(page) => Ok(*page),
            other => bail!("unexpected reply: {other:?}"),
        }
    }

    fn search_op(query: &str) -> MemberOperation {
        MemberOperation::Search {
            input: SearchInput {
                query: query.into(),
                match_mode: MatchMode::Terms,
                kind: None,
                filters: ResultFilters::default(),
                order: ResultOrder::Best,
                limit: 20,
                detail: false,
            },
            depth: 20,
        }
    }

    fn overview_op() -> MemberOperation {
        MemberOperation::Overview(Box::new(MemberOverview {
            folder: "Workspace".into(),
            input: ProfileRequest {
                component: None,
                active_path: None,
                focus: None,
                brief: false,
                limit: 8,
            },
            active: None,
            skip: 0,
            depth: 10,
            work: ProfileWork::default(),
        }))
    }

    fn map_op() -> MemberOperation {
        MemberOperation::Map(Box::new(MemberMapAsk {
            lookups: Vec::new(),
            checks: Vec::new(),
        }))
    }
}

fn create_dir_link(link: &Path, target: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let plain = |p: &Path| {
            let s = p.to_string_lossy();
            s.strip_prefix(r"\\?\").unwrap_or(&s).replace('/', "\\")
        };
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J", &plain(link), &plain(target)])
            .stdout(std::process::Stdio::null())
            .status()?;
        anyhow::ensure!(status.success(), "mklink /J failed");
        Ok(())
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)?;
        Ok(())
    }
}

/// Try creating a file symlink; returns `Ok(false)` on Windows without
/// symlink privileges so tests can verify file symlinks whenever permitted.
fn try_create_file_link(link: &Path, target: &Path) -> Result<bool> {
    #[cfg(windows)]
    {
        match std::os::windows::fs::symlink_file(target, link) {
            Ok(()) => Ok(true),
            Err(err) if err.raw_os_error() == Some(1314) => Ok(false), // ERROR_PRIVILEGE_NOT_HELD
            Err(err) => Err(err.into()),
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)?;
        Ok(true)
    }
}

#[test]
fn skipped_link_is_reported_in_status_omissions_and_search_coverage() -> Result<()> {
    let outside = tempfile::tempdir()?;
    fs::write(outside.path().join("secret.txt"), "outside_secret_token\n")?;
    let ws = Workspace::new(&[("hello.txt", "hello_indexed_token\n")])?;
    create_dir_link(&ws.root.path().join("linked_dir"), outside.path())?;
    ws.index()?;

    let status = ws.owner.status_summary()?;
    assert_eq!(status["omissions"]["skipped_links"]["total"], 1);
    assert_eq!(
        status["omissions"]["skipped_links"]["paths"],
        serde_json::json!(["linked_dir"])
    );
    // Link target MUST NEVER be followed or named anywhere in status or search!
    let status_text = status.to_string();
    assert!(
        !status_text.contains("secret.txt")
            && !status_text.contains(&outside.path().to_string_lossy().to_string()),
        "target must never be named in status: {status_text}"
    );
    let secret_search = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("outside_secret_token"),
    )?;
    let MemberOutput::Search(search_out) = &secret_search.output else {
        bail!("expected search output");
    };
    assert!(
        search_out.hits.is_empty(),
        "linked target outside root must never be indexed"
    );

    // Search, Overview, and Map all carry CoverageGap::SkippedLinks for Owner.
    let expected_gap = CoverageGap::SkippedLinks {
        index_id: index_id(),
        links: Some(1),
        directories: cfg!(windows).then_some(1),
    };
    assert!(
        secret_search.gaps.contains(&expected_gap),
        "search gaps missing expected SkippedLinks: {:?}",
        secret_search.gaps
    );
    let ov = ws.member_read(ReadAudience::Owner, &[], Workspace::overview_op())?;
    assert!(
        ov.gaps.contains(&expected_gap),
        "overview gaps missing expected SkippedLinks: {:?}",
        ov.gaps
    );
    let mp = ws.member_read(ReadAudience::Owner, &[], Workspace::map_op())?;
    assert!(
        mp.gaps.contains(&expected_gap),
        "map gaps missing expected SkippedLinks: {:?}",
        mp.gaps
    );

    // Removing the link clears skipped_links from status and gaps!
    #[cfg(windows)]
    fs::remove_dir(ws.root.path().join("linked_dir"))?;
    #[cfg(not(windows))]
    fs::remove_file(ws.root.path().join("linked_dir"))?;
    ws.index()?;
    let clean_status = ws.owner.status_summary()?;
    assert!(
        clean_status["omissions"]["skipped_links"].is_null(),
        "removing link must clear skipped_links: {clean_status}"
    );
    let clean_search = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("hello_indexed_token"),
    )?;
    assert!(
        !clean_search
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::SkippedLinks { .. })),
        "removing link must clear SkippedLinks gap: {:?}",
        clean_search.gaps
    );
    Ok(())
}

#[test]
fn broken_link_and_file_link_and_ignored_and_excluded_links_behave_correctly() -> Result<()> {
    let outside = tempfile::tempdir()?;
    let target_file = outside.path().join("ext.txt");
    fs::write(&target_file, "never_read_ext\n")?;
    let broken_target = outside.path().join("ephemeral_dir");
    fs::create_dir(&broken_target)?;

    let mut ws = Workspace::new(&[
        ("hello.txt", "indexed_body\n"),
        (".airkignore", "ignored_dir/\n"),
        ("ignored_dir/keep.txt", "ignored\n"),
        ("denied_dir/secret.txt", "denied\n"),
    ])?;
    ws.attach_deny("denied_dir")?;

    // 1. Broken/dangling directory link (target deleted after link creation).
    create_dir_link(&ws.root.path().join("broken_link"), &broken_target)?;
    fs::remove_dir(&broken_target)?;

    // 2. Ignored link (inside .airkignore directory) -> MUST NOT be counted!
    create_dir_link(
        &ws.root.path().join("ignored_dir/hidden_link"),
        outside.path(),
    )?;

    // 3. Permanently excluded link (inside SourcePolicy deny) -> MUST NOT be counted!
    create_dir_link(
        &ws.root.path().join("denied_dir/secret_link"),
        outside.path(),
    )?;

    // 4. Optional file symlink when OS privileges allow.
    let has_file_link = try_create_file_link(&ws.root.path().join("file_link.txt"), &target_file)?;

    ws.index()?;
    let status = ws.owner.status_summary()?;
    let expected_total = if has_file_link { 2 } else { 1 };
    assert_eq!(
        status["omissions"]["skipped_links"]["total"], expected_total,
        "only admitted links (broken + optional file link) must be counted: {status}"
    );
    let paths = status["omissions"]["skipped_links"]["paths"]
        .as_array()
        .context("paths array")?;
    let names: Vec<&str> = paths.iter().filter_map(|v| v.as_str()).collect();
    assert!(names.contains(&"broken_link"), "names={names:?}");
    assert!(!names.iter().any(|n| n.contains("hidden_link")));
    assert!(!names.iter().any(|n| n.contains("secret_link")));
    if has_file_link {
        assert!(names.contains(&"file_link.txt"), "names={names:?}");
    }
    Ok(())
}

#[test]
fn two_roots_path_scoped_pass_and_bounded_truncation_work() -> Result<()> {
    let outside = tempfile::tempdir()?;
    let mut ws = Workspace::new(&[("a.txt", "alpha\n")])?;
    ws.add_extra_root("docs", &[("b.txt", "beta\n")])?;
    // Create 10 links across primary (9) and @docs (1) -> exceeds 8-example cap!
    for i in 0..9 {
        create_dir_link(&ws.root.path().join(format!("link_{i:02}")), outside.path())?;
    }
    create_dir_link(
        &ws.extra.as_ref().unwrap().path().join("extra_link"),
        outside.path(),
    )?;
    ws.index()?;

    let status = ws.owner.status_summary()?;
    assert_eq!(status["omissions"]["skipped_links"]["total"], 10);
    assert_eq!(status["omissions"]["skipped_links"]["truncated"], true);
    assert_eq!(
        status["omissions"]["skipped_links"]["paths"]
            .as_array()
            .unwrap()
            .len(),
        8
    );

    // Path-scoped pass over `a.txt` MUST preserve stored skipped_links!
    fs::write(ws.root.path().join("a.txt"), "alpha updated\n")?;
    ws.owner.index_paths(&["a.txt".into()])?;
    let after_scoped = ws.owner.status_summary()?;
    assert_eq!(
        after_scoped["omissions"]["skipped_links"]["total"], 10,
        "path-scoped pass must preserve stored skipped_links: {after_scoped}"
    );
    Ok(())
}

#[test]
fn restricted_agent_learns_nothing_about_withheld_links_and_gets_no_count_for_admitted_links()
-> Result<()> {
    let outside = tempfile::tempdir()?;
    let ws = Workspace::new(&[
        ("open/readme.txt", "public_search_word\n"),
        ("private/secret.txt", "private_word\n"),
    ])?;
    // Only a link inside `private/` (which is withheld from the agent).
    create_dir_link(&ws.root.path().join("private/hidden_link"), outside.path())?;
    ws.index()?;

    // Restricted agent sees NO SkippedLinks gap when the only link is withheld!
    let hidden_search = ws.member_read(
        ReadAudience::Agent,
        &["private"],
        Workspace::search_op("public_search_word"),
    )?;
    assert!(
        !hidden_search
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::SkippedLinks { .. })),
        "restricted agent must not learn about withheld link: {:?}",
        hidden_search.gaps
    );

    // Now add a second link in `open/` (admitted to agent).
    create_dir_link(&ws.root.path().join("open/visible_link"), outside.path())?;
    ws.index()?;

    // Restricted agent gets SkippedLinks gap WITHOUT any count (`links: None, directories: None`).
    let visible_search = ws.member_read(
        ReadAudience::Agent,
        &["private"],
        Workspace::search_op("public_search_word"),
    )?;
    assert!(
        visible_search.gaps.contains(&CoverageGap::SkippedLinks {
            index_id: index_id(),
            links: None,
            directories: None,
        }),
        "restricted agent with admitted link must get count-free SkippedLinks gap: {:?}",
        visible_search.gaps
    );
    // Owner still sees exact count (2).
    let owner_search = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("public_search_word"),
    )?;
    assert!(
        owner_search.gaps.contains(&CoverageGap::SkippedLinks {
            index_id: index_id(),
            links: Some(2),
            directories: cfg!(windows).then_some(2),
        }),
        "owner must see exact link count: {:?}",
        owner_search.gaps
    );
    Ok(())
}

#[test]
fn restricted_agent_with_truncated_skipped_links_list_gets_no_signal() -> Result<()> {
    // Question 7: when > MAX_SKIPPED_LINK_PATHS (1,024) links exist and every
    // listed path is withheld from a restricted agent, the stored list is
    // truncated (`is_truncated() == true`) and a cut list is never a signal:
    // the agent sees no SkippedLinks gap.
    let outside = tempfile::tempdir()?;
    let ws = Workspace::new(&[
        ("a_private/secret.txt", "private_word\n"),
        ("z_open/readme.txt", "public_trunc_word\n"),
    ])?;
    let priv_dir = ws.root.path().join("a_private");
    #[cfg(windows)]
    {
        let status = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "1000..2024 | ForEach-Object { [void](New-Item -ItemType Junction -Path (Join-Path $env:LINK_DIR \"link_$_\") -Target $env:LINK_TGT) }",
            ])
            .env("LINK_DIR", &priv_dir)
            .env("LINK_TGT", outside.path())
            .status()
            .context("batch junction creation")?;
        if !status.success() {
            bail!("batch junction creation failed with {status}");
        }
    }
    #[cfg(not(windows))]
    {
        for i in 1000..=2024 {
            std::os::unix::fs::symlink(outside.path(), priv_dir.join(format!("link_{i}")))?;
        }
    }
    ws.index()?;

    let status = ws.owner.status_summary()?;
    assert_eq!(status["omissions"]["skipped_links"]["total"], 1025);
    assert_eq!(status["omissions"]["skipped_links"]["truncated"], true);

    let agent_search = ws.member_read(
        ReadAudience::Agent,
        &["a_private"],
        Workspace::search_op("public_trunc_word"),
    )?;
    assert!(
        !agent_search
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::SkippedLinks { .. })),
        "cut list must never signal SkippedLinks to a restricted agent when no listed link is visible: {:?}",
        agent_search.gaps
    );
    // Owner still sees exact count (1,025).
    let owner_search = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("public_trunc_word"),
    )?;
    assert!(
        owner_search.gaps.contains(&CoverageGap::SkippedLinks {
            index_id: index_id(),
            links: Some(1025),
            directories: cfg!(windows).then_some(1025),
        }),
        "owner must see exact truncated link count: {:?}",
        owner_search.gaps
    );
    Ok(())
}

#[test]
fn f7_b3_8_in_folder_links_clear_gap_keep_status_and_update_when_target_changes() -> Result<()> {
    let outside = tempfile::tempdir()?;
    fs::write(outside.path().join("ext.txt"), "outside_only_token\n")?;

    let ws = Workspace::new(&[
        ("AGENTS.md", "standing rules token_agents\n"),
        ("src/lib.rs", "pub fn token_src() -> i32 { 1 }\n"),
        ("docs/guide.md", "guide token_docs\n"),
    ])?;

    // 1. Directory link to indexed `src/` (relative `../src` on Unix; canonical
    //    absolute NTFS junction on Windows).
    #[cfg(unix)]
    std::os::unix::fs::symlink("../src", ws.root.path().join("docs/link_src"))?;
    #[cfg(windows)]
    create_dir_link(
        &ws.root.path().join("docs/link_src"),
        &ws.root.path().join("src").canonicalize()?,
    )?;

    // 2. Relative file link (`CLAUDE.md` -> `AGENTS.md`) when OS permits.
    let has_file_link =
        try_create_file_link(&ws.root.path().join("CLAUDE.md"), Path::new("AGENTS.md"))?;
    ws.index()?;

    // Status STILL lists every skipped link (both dir link and optional file link).
    let expected_status_total = if has_file_link { 2 } else { 1 };
    let status = ws.owner.status_summary()?;
    assert_eq!(
        status["omissions"]["skipped_links"]["total"], expected_status_total,
        "status must list every skipped link: {status}"
    );
    // Neither status nor search replies may ever carry any private `indexed_target` field.
    assert!(
        !status.to_string().contains("indexed_target"),
        "status must never expose indexed_target: {status}"
    );

    // Search, Overview, and Map have NO SkippedLinks gap because every link
    // points to an indexed target inside the same folder and selection!
    for (label, page) in [
        (
            "search",
            ws.member_read(
                ReadAudience::Owner,
                &[],
                Workspace::search_op("token_agents"),
            )?,
        ),
        (
            "overview",
            ws.member_read(ReadAudience::Owner, &[], Workspace::overview_op())?,
        ),
        (
            "map",
            ws.member_read(ReadAudience::Owner, &[], Workspace::map_op())?,
        ),
    ] {
        assert!(
            !page
                .gaps
                .iter()
                .any(|g| matches!(g, CoverageGap::SkippedLinks { .. })),
            "{label} must have no SkippedLinks gap when all links target indexed files here: {:?}",
            page.gaps
        );
    }

    // 3. Add one link to an OUTSIDE folder: Status counts N+1, Search gap counts ONLY 1!
    create_dir_link(&ws.root.path().join("outside_link"), outside.path())?;
    ws.index()?;
    let mixed_status = ws.owner.status_summary()?;
    assert_eq!(
        mixed_status["omissions"]["skipped_links"]["total"],
        expected_status_total + 1
    );
    let mixed_search = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("token_agents"),
    )?;
    assert!(
        mixed_search.gaps.contains(&CoverageGap::SkippedLinks {
            index_id: index_id(),
            links: Some(1),
            directories: cfg!(windows).then_some(1),
        }),
        "coverage gap must count only links that still matter (1), got {:?}",
        mixed_search.gaps
    );

    // 4. Addition 4: remove the outside link AND remove the indexed target file
    //    `src/lib.rs` (leaving `src/` empty with no indexed file): next complete
    //    scan clears `indexed_target` so `docs/link_src` now enters the gap!
    #[cfg(windows)]
    fs::remove_dir(ws.root.path().join("outside_link"))?;
    #[cfg(not(windows))]
    fs::remove_file(ws.root.path().join("outside_link"))?;
    fs::remove_file(ws.root.path().join("src/lib.rs"))?;
    ws.index()?;

    let after_target_removed = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("token_agents"),
    )?;
    assert!(
        after_target_removed
            .gaps
            .contains(&CoverageGap::SkippedLinks {
                index_id: index_id(),
                links: Some(1),
                directories: cfg!(windows).then_some(1),
            }),
        "removing the indexed target must return the link to the coverage gap: {:?}",
        after_target_removed.gaps
    );

    // Re-adding `src/lib.rs` updates the stored field again and clears the gap!
    fs::write(
        ws.root.path().join("src/lib.rs"),
        "pub fn token_src() -> i32 { 2 }\n",
    )?;
    ws.index()?;
    let after_target_restored = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("token_agents"),
    )?;
    assert!(
        !after_target_restored
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::SkippedLinks { .. })),
        "restoring the indexed target must clear the coverage gap again: {:?}",
        after_target_restored.gaps
    );
    Ok(())
}

#[test]
fn f7_b3_8_doubtful_in_folder_links_stay_in_coverage_gap() -> Result<()> {
    let outside = tempfile::tempdir()?;
    fs::write(outside.path().join("ext.txt"), "ext\n")?;
    let mut ws = Workspace::new(&[
        ("hello.txt", "indexed_doubt_token\n"),
        (".airkignore", "ignored_dir/\n"),
        ("ignored_dir/a.txt", "ignored_body\n"),
        ("denied_dir/b.txt", "denied_body\n"),
        ("real_dir/c.txt", "real_body\n"),
        ("pdf_only/doc.pdf", "%PDF-1.4\n"),
    ])?;
    ws.attach_deny("denied_dir")?;
    fs::create_dir_all(ws.root.path().join("empty_dir"))?;

    // 1. Target outside folder.
    create_dir_link(&ws.root.path().join("l_outside"), outside.path())?;
    // 2. Broken / missing target.
    let missing_dir = ws.root.path().join("gone_dir");
    fs::create_dir(&missing_dir)?;
    create_dir_link(&ws.root.path().join("l_missing"), &missing_dir)?;
    fs::remove_dir(&missing_dir)?;
    // 3. Ignored target.
    create_dir_link(
        &ws.root.path().join("l_ignored"),
        &ws.root.path().join("ignored_dir").canonicalize()?,
    )?;
    // 4. Permanently excluded target.
    create_dir_link(
        &ws.root.path().join("l_denied"),
        &ws.root.path().join("denied_dir").canonicalize()?,
    )?;
    // 5. Empty folder target (no indexed files).
    create_dir_link(
        &ws.root.path().join("l_empty"),
        &ws.root.path().join("empty_dir").canonicalize()?,
    )?;
    // 6. Folder with only omitted PDF (no indexed files).
    create_dir_link(
        &ws.root.path().join("l_pdf_only"),
        &ws.root.path().join("pdf_only").canonicalize()?,
    )?;
    // 7. Target behind another link: `hop_link` -> `real_dir` (valid, not in gap),
    //    `l_chain` -> `hop_link` (behind a link -> MUST stay in gap!).
    let real_canon = ws.root.path().join("real_dir").canonicalize()?;
    create_dir_link(&ws.root.path().join("hop_link"), &real_canon)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink("hop_link", ws.root.path().join("l_chain"))?;
    #[cfg(windows)]
    {
        // Point junction directly at `<canon_root>\hop_link` (without canonicalizing `hop_link`).
        let root_canon = ws.root.path().canonicalize()?;
        create_dir_link(
            &ws.root.path().join("l_chain"),
            &root_canon.join("hop_link"),
        )?;
    }
    // 8. Different upper/lower case (`REAL_DIR` vs `real_dir`) -> MUST stay in gap!
    #[cfg(unix)]
    std::os::unix::fs::symlink("REAL_DIR", ws.root.path().join("l_wrong_case"))?;
    #[cfg(windows)]
    {
        let root_canon = ws.root.path().canonicalize()?;
        create_dir_link(
            &ws.root.path().join("l_wrong_case"),
            &root_canon.join("REAL_DIR"),
        )?;
    }
    // 9. `..` through a symlink on Unix (`hop_link/../real_dir` -> MUST stay in gap!).
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        "hop_link/../real_dir",
        ws.root.path().join("l_dotdot_via_link"),
    )?;

    ws.index()?;
    let expected_doubtful: u64 = if cfg!(unix) { 9 } else { 8 };
    // Total in status includes `hop_link` (1 valid in-folder link) + all doubtful links.
    let status = ws.owner.status_summary()?;
    assert_eq!(
        status["omissions"]["skipped_links"]["total"],
        expected_doubtful + 1,
        "status must count every skipped link: {status}"
    );
    // Coverage gap counts ONLY the doubtful links (`hop_link` is excluded from the gap).
    let search = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("indexed_doubt_token"),
    )?;
    assert!(
        search.gaps.contains(&CoverageGap::SkippedLinks {
            index_id: index_id(),
            links: Some(expected_doubtful),
            directories: cfg!(windows).then_some(expected_doubtful),
        }),
        "every doubtful link must stay in the gap (expected {expected_doubtful}), got {:?}",
        search.gaps
    );
    Ok(())
}

#[test]
fn f7_b3_8_narrowed_selection_and_restricted_agent_enforce_rule_5() -> Result<()> {
    let ws = Workspace::new(&[
        ("src/code.rs", "pub fn code_tok() {}\n"),
        ("docs/sub/note.md", "docs_sub_tok\n"),
        ("open/sub/pub.txt", "open_pub_tok\n"),
        ("private/sec.txt", "private_sec_tok\n"),
        ("mixed/secret/only.txt", "mixed_secret_tok\n"),
    ])?;

    let src_canon = ws.root.path().join("src").canonicalize()?;
    let docs_sub_canon = ws.root.path().join("docs/sub").canonicalize()?;
    let open_sub_canon = ws.root.path().join("open/sub").canonicalize()?;
    let private_canon = ws.root.path().join("private").canonicalize()?;
    let mixed_canon = ws.root.path().join("mixed").canonicalize()?;

    // Inside `docs/`: one link pointing inside `docs` (`docs/sub`), one pointing outside `docs` (`src`).
    create_dir_link(&ws.root.path().join("docs/link_inside"), &docs_sub_canon)?;
    create_dir_link(&ws.root.path().join("docs/link_to_src"), &src_canon)?;
    // Inside `open/`: one link pointing to visible `open/sub`.
    create_dir_link(&ws.root.path().join("open/link_ok"), &open_sub_canon)?;
    ws.index()?;

    // 1. Whole-folder Owner read: all 3 targets are indexed & admitted -> NO gap!
    let whole_search = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("docs_sub_tok"),
    )?;
    assert!(
        !whole_search
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::SkippedLinks { .. })),
        "whole-folder read must have no SkippedLinks gap: {:?}",
        whole_search.gaps
    );

    // 2. Narrowed Owner read to `docs`: `docs/link_inside` is covered, `docs/link_to_src`
    //    leads outside `docs` -> gap reports EXACTLY 1 link!
    let docs_search = ws.member_read_selection(
        ReadAudience::Owner,
        vec![ReadArm::below(at("docs"))],
        &[],
        &[],
        Workspace::search_op("docs_sub_tok"),
    )?;
    assert!(
        docs_search.gaps.contains(&CoverageGap::SkippedLinks {
            index_id: index_id(),
            links: Some(1),
            directories: cfg!(windows).then_some(1),
        }),
        "narrowed docs search must report 1 link (to src outside docs): {:?}",
        docs_search.gaps
    );

    // 3. Restricted agent with `mixed/secret` and `private` withheld:
    //    `open/link_ok` points to `open/sub` (visible, nothing withheld below it) -> NO gap!
    let agent_clean = ws.member_read_selection(
        ReadAudience::Agent,
        vec![ReadArm::below(at(""))],
        &[],
        &["mixed/secret", "private"],
        Workspace::search_op("open_pub_tok"),
    )?;
    assert!(
        !agent_clean
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::SkippedLinks { .. })),
        "restricted agent with only links to visible targets must see no gap: {:?}",
        agent_clean.gaps
    );

    // 4. Add a visible link pointing to `mixed` (which only has withheld `mixed/secret/only.txt`):
    //    MUST show count-free gap so `mixed` cannot act as an existence oracle!
    create_dir_link(&ws.root.path().join("open/link_to_mixed"), &mixed_canon)?;
    ws.index()?;
    let agent_mixed = ws.member_read_selection(
        ReadAudience::Agent,
        vec![ReadArm::below(at(""))],
        &[],
        &["mixed/secret", "private"],
        Workspace::search_op("open_pub_tok"),
    )?;
    assert!(
        agent_mixed.gaps.contains(&CoverageGap::SkippedLinks {
            index_id: index_id(),
            links: None,
            directories: None,
        }),
        "link to folder containing withheld subtree must stay in count-free gap for restricted agent: {:?}",
        agent_mixed.gaps
    );

    // 4b. Same link to `mixed`, but the denial uses an alternate case spelling
    //     (`Mixed/secret`): `withholds` must still keep the link in the gap!
    let agent_mixed_alt_case = ws.member_read_selection(
        ReadAudience::Agent,
        vec![ReadArm::below(at(""))],
        &[],
        &["Mixed/secret", "private"],
        Workspace::search_op("open_pub_tok"),
    )?;
    assert!(
        agent_mixed_alt_case
            .gaps
            .contains(&CoverageGap::SkippedLinks {
                index_id: index_id(),
                links: None,
                directories: None,
            }),
        "denial spelled Mixed/secret under link to mixed must keep count-free gap: {:?}",
        agent_mixed_alt_case.gaps
    );

    // 5. Replace `link_to_mixed` with a visible link directly to withheld `private`:
    //    MUST show count-free gap (identical to an outside/missing target)!
    #[cfg(windows)]
    fs::remove_dir(ws.root.path().join("open/link_to_mixed"))?;
    #[cfg(not(windows))]
    fs::remove_file(ws.root.path().join("open/link_to_mixed"))?;
    create_dir_link(&ws.root.path().join("open/link_to_private"), &private_canon)?;
    ws.index()?;
    let agent_withheld = ws.member_read_selection(
        ReadAudience::Agent,
        vec![ReadArm::below(at(""))],
        &[],
        &["mixed/secret", "private"],
        Workspace::search_op("open_pub_tok"),
    )?;
    assert!(
        agent_withheld.gaps.contains(&CoverageGap::SkippedLinks {
            index_id: index_id(),
            links: None,
            directories: None,
        }),
        "visible link to withheld target must show count-free gap for restricted agent: {:?}",
        agent_withheld.gaps
    );
    Ok(())
}

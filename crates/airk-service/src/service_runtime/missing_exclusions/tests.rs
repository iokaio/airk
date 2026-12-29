// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    generated_files::{GeneratedFilesChoices, KeptClass, KeptFolder, KeptFolders},
    identity::Incarnation,
    index_catalog::{CatalogRevision, DenyId, IndexId, SourceRootId},
    service::MAX_FRAME_BYTES,
    size_exclusions::{SizeExclusion, SizeLimit},
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourceRoot},
};
use anyhow::{Context, Result};
use std::fs;

fn policy(roots: &[PathBuf], paths: &[(usize, &str, PathScope, DenyReason)]) -> SourcePolicy {
    let roots: Vec<_> = roots
        .iter()
        .enumerate()
        .map(|(i, root)| SourceRoot {
            id: SourceRootId::from_identity(Incarnation::from_bytes([i as u8 + 2; 16])),
            canonical_path: root.to_str().unwrap().into(),
            owner: i == 0,
            aliases: if i == 0 {
                vec![]
            } else {
                vec![format!("extra-{i}")]
            },
        })
        .collect();
    let denies = paths
        .iter()
        .enumerate()
        .map(|(i, (root, path, kind, reason))| DenyRule {
            source_root_id: roots[*root].id,
            rule_id: DenyId::from_identity(Incarnation::from_bytes([(i + 1) as u8; 16])),
            path: (*path).into(),
            kind: *kind,
            reason: *reason,
            size: (*reason == DenyReason::Size).then_some(SizeExclusion {
                limit: SizeLimit::SourceBytes,
                allowed: 5,
                measured: 10,
                source_bytes: 6,
                files: 1,
                extracted_bytes: None,
            }),
            created_epoch: CatalogRevision::INITIAL,
        })
        .collect();
    SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
        owner_binding: Sha256Digest::from_bytes([9; 32]),
        namespace: "collections-1.4".into(),
        collection: "sample".into(),
        epoch: CatalogRevision::INITIAL,
        roots,
        positive_includes: None,
        denies,
        generated_files: None,
    }
}

/// The confirmed misses of a policy whose folders were never remembered.
async fn missing(
    probes: &Arc<RootProbes>,
    context: &ReadAttemptContext,
    policy: &SourcePolicy,
    recorded: Sha256Digest,
    room: usize,
) -> Option<MissingExclusions> {
    let (missing, renamed) =
        observe_folder(probes, context, policy, Vec::new(), Some(recorded), room).await;
    assert_eq!(renamed, None);
    missing
}

fn root_digest(roots: &[PathBuf]) -> Result<Sha256Digest> {
    let mut identities = Vec::new();
    for root in roots {
        identities.push(RootIdentity::of(root)?.canonical_bytes());
    }
    Ok(scanned_roots_digest(identities))
}

fn read_for(limit: Duration) -> ReadAttemptContext {
    ReadAttemptContext::new(Instant::now() + limit, Default::default())
}

fn path_candidate(root: &Path, path: &str, scope: PathScope) -> Candidate {
    let own = policy(&[root.into()], &[(0, path, scope, DenyReason::Trim)]);
    folder_candidates(&own)
        .into_values()
        .flatten()
        .next()
        .unwrap()
}

fn checked(path: &Path, relative: &str, scope: PathScope) -> Result<Finding> {
    let root = OpenedDirectory::open(path)?;
    Ok(check(
        path,
        &root,
        &path_candidate(path, relative, scope),
        &mut FolderWalk::new(&root),
        &|| true,
    ))
}

#[test]
fn each_source_groups_candidates_with_common_parents() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let roots = [temp.path().join("main"), temp.path().join("extra")];
    let saved = policy(
        &roots,
        &[
            (0, "logs/b", PathScope::Subtree, DenyReason::Trim),
            (1, "output/b", PathScope::Subtree, DenyReason::Trim),
            (0, "cache/a", PathScope::Subtree, DenyReason::Trim),
            (1, "output/a", PathScope::Subtree, DenyReason::Trim),
            (0, "logs/a", PathScope::Subtree, DenyReason::Trim),
        ],
    );
    let candidates = folder_candidates(&saved);
    let paths = |root: &Path| {
        candidates[root]
            .iter()
            .map(|candidate| candidate.at.path.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(paths(&roots[0]), ["cache/a", "logs/a", "logs/b"]);
    assert_eq!(paths(&roots[1]), ["output/a", "output/b"]);
    Ok(())
}

#[test]
fn only_definite_absence_with_a_proved_parent_counts() {
    for kind in [
        ErrorKind::PermissionDenied,
        ErrorKind::NotADirectory,
        ErrorKind::NotConnected,
        ErrorKind::TimedOut,
    ] {
        assert_eq!(
            absence(kind, || panic!("an unrelated error should stop the check")),
            Finding::Unknown
        );
    }
    assert_eq!(absence(ErrorKind::NotFound, || false), Finding::Unknown);
    assert_eq!(absence(ErrorKind::NotFound, || true), Finding::Missing);
}

#[test]
fn an_excluded_build_folder_and_file_can_disappear_and_return() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let path = temp.path().canonicalize()?;
    for (name, kind) in [
        ("target", PathScope::Subtree),
        ("notes.txt", PathScope::Exact),
    ] {
        let target = path.join(name);
        if kind == PathScope::Exact {
            fs::write(&target, "example")?;
        } else {
            fs::create_dir(&target)?;
        }
        assert_eq!(checked(&path, name, kind)?, Finding::Present);
        if kind == PathScope::Exact {
            fs::remove_file(&target)?;
        } else {
            fs::remove_dir(&target)?;
        }
        assert_eq!(checked(&path, name, kind)?, Finding::Missing);
        if kind == PathScope::Exact {
            fs::write(&target, "example")?;
        } else {
            fs::create_dir(&target)?;
        }
        assert_eq!(checked(&path, name, kind)?, Finding::Present);
    }
    Ok(())
}

#[test]
fn mismatched_kinds_and_unreadable_parents_are_uncertain() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let path = temp.path().canonicalize()?;
    fs::write(path.join("file"), "example")?;
    fs::create_dir(path.join("folder"))?;
    assert_eq!(
        checked(&path, "file", PathScope::Subtree)?,
        Finding::Unknown
    );
    assert_eq!(
        checked(&path, "folder", PathScope::Exact)?,
        Finding::Unknown
    );
    assert_eq!(
        checked(&path, "file/absent", PathScope::Subtree)?,
        Finding::Unknown
    );

    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
        let _protected = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path.join("folder"))?;
        assert_eq!(
            checked(&path, "folder/absent", PathScope::Subtree)?,
            Finding::Unknown
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let parent = path.join("folder");
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o000))?;
        let found = checked(&path, "folder/absent", PathScope::Subtree);
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700))?;
        assert_eq!(found?, Finding::Unknown);
    }
    Ok(())
}

#[test]
fn a_redirected_parent_is_uncertain() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let path = temp.path().canonicalize()?;
    let actual = path.join("ordinary");
    fs::create_dir(&actual)?;
    let link = path.join("alias");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&actual, &link)?;
    #[cfg(windows)]
    {
        fn regular(path: &Path) -> &str {
            let text = path.to_str().unwrap();
            text.strip_prefix(r"\\?\").unwrap_or(text)
        }
        let created = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/j", regular(&link), regular(&actual)])
            .output()?;
        assert!(
            created.status.success(),
            "isolated junction creation failed: {:?}",
            created.stderr
        );
    }
    assert_eq!(
        checked(&path, "alias/absent", PathScope::Subtree)?,
        Finding::Unknown
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::symlink_dir;
        use windows_sys::Win32::Foundation::ERROR_PRIVILEGE_NOT_HELD;
        fs::remove_dir(&link)?;
        match symlink_dir(&actual, &link) {
            Ok(()) => {
                assert!(fs::symlink_metadata(&link)?.file_type().is_symlink());
                assert_eq!(
                    checked(&path, "alias/absent", PathScope::Subtree)?,
                    Finding::Unknown
                );
                fs::remove_dir(&link)?;
            }
            Err(error) if error.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD as i32) => {
                eprintln!("Windows directory symlink unavailable for this account");
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[test]
fn case_and_non_ascii_parents_follow_the_native_policy() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let path = temp.path().canonicalize()?;
    fs::create_dir(path.join("Archive"))?;
    fs::create_dir(path.join("café"))?;
    let case = if cfg!(any(windows, target_os = "macos")) {
        Finding::Present
    } else {
        Finding::Missing
    };
    assert_eq!(checked(&path, "archive", PathScope::Subtree)?, case);
    let absent = if cfg!(any(windows, target_os = "macos")) {
        Finding::Unknown
    } else {
        Finding::Missing
    };
    assert_eq!(checked(&path, "café/work", PathScope::Subtree)?, absent);
    assert_eq!(checked(&path, "cafés", PathScope::Subtree)?, absent);
    Ok(())
}

#[tokio::test]
async fn a_provisional_miss_is_discarded_when_the_saved_policy_or_registration_changes()
-> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let root = temp.path().canonicalize()?;
    let register = |directory: &str| {
        ProjectRegistration::new(
            root.to_string_lossy().into_owned(),
            root.join(directory).to_string_lossy().into_owned(),
            "sample".into(),
        )
    };
    let registration = register("data")?;
    let roots = std::slice::from_ref(&root);
    let mut saved = policy(
        roots,
        &[(0, "archive", PathScope::Subtree, DenyReason::Trim)],
    );
    saved.owner_binding = registration.binding;
    let digest = saved.identity()?;
    let probes = Arc::new(RootProbes::bounded(4, 2));
    let report = missing(
        &probes,
        &read_for(Duration::from_secs(5)),
        &saved,
        root_digest(roots)?,
        1024,
    )
    .await
    .context("provisional miss")?;
    assert_eq!(report.paths[0].path, "archive");
    assert!(same_saved_policy(
        &registration,
        digest,
        Some((registration.clone(), saved.clone(), Vec::new()))
    ));

    let mut changed = saved.clone();
    changed.denies.clear();
    assert!(!same_saved_policy(
        &registration,
        digest,
        Some((registration.clone(), changed, Vec::new()))
    ));
    assert!(!same_saved_policy(
        &registration,
        digest,
        Some((register("moved-data")?, saved, Vec::new()))
    ));
    assert!(!same_saved_policy(&registration, digest, None));
    Ok(())
}

/// The rule for generated files leaves folders out without an exclusion, and
/// the policy names only the folders that the user keeps. Neither is an
/// exclusion that can be missing.
#[tokio::test]
async fn choices_about_generated_files_are_no_exclusions_but_part_of_the_policy() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let root = temp.path().canonicalize()?;
    let roots = std::slice::from_ref(&root);
    let registration = ProjectRegistration::new(
        root.to_string_lossy().into_owned(),
        root.join("data").to_string_lossy().into_owned(),
        "sample".into(),
    )?;
    let mut saved = policy(
        roots,
        &[(0, "archive", PathScope::Subtree, DenyReason::Trim)],
    );
    saved.owner_binding = registration.binding;
    let before = saved.identity()?;
    let source = saved.roots[0].id;
    // No kept folder exists on disk any more.
    let mut kept = vec![
        KeptFolders::Folder(KeptFolder {
            root: source,
            path: "exports/runs".into(),
        }),
        KeptFolders::Class(KeptClass {
            root: source,
            parent: "sessions".into(),
            name: "events".into(),
        }),
    ];
    kept.sort();
    saved.generated_files = Some(GeneratedFilesChoices {
        kept,
        ..GeneratedFilesChoices::turned_on()
    });
    saved.validate()?;

    let probes = Arc::new(RootProbes::bounded(4, 2));
    let report = missing(
        &probes,
        &read_for(Duration::from_secs(5)),
        &saved,
        root_digest(roots)?,
        24 * 1024,
    )
    .await
    .context("the missing exclusion")?;
    let named: Vec<_> = report.paths.iter().map(|at| at.path.as_str()).collect();
    assert_eq!(
        (report.total, report.truncated, named),
        (1, false, vec!["archive"])
    );

    // A choice made during the look is a new policy, so the look is discarded.
    assert!(!same_saved_policy(
        &registration,
        before,
        Some((registration.clone(), saved.clone(), Vec::new()))
    ));
    assert!(same_saved_policy(
        &registration,
        saved.identity()?,
        Some((registration.clone(), saved.clone(), Vec::new()))
    ));

    saved.denies.clear();
    assert!(folder_candidates(&saved).values().all(Vec::is_empty));
    Ok(())
}

#[tokio::test]
async fn a_second_root_uses_its_own_exclusion_and_both_roots_must_be_proved() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let base = temp.path().canonicalize()?;
    let roots = vec![base.join("one"), base.join("two")];
    for root in &roots {
        fs::create_dir(root)?;
    }
    fs::create_dir(roots[0].join("archive"))?;
    let saved = root_digest(&roots)?;
    let policy = policy(
        &roots,
        &[
            (0, "archive", PathScope::Subtree, DenyReason::Trim),
            (1, "archive", PathScope::Subtree, DenyReason::Size),
        ],
    );
    let probes = Arc::new(RootProbes::bounded(4, 2));
    let report = missing(
        &probes,
        &read_for(Duration::from_secs(5)),
        &policy,
        saved,
        24 * 1024,
    )
    .await
    .context("the second root has a missing size exclusion")?;
    assert_eq!(report.total, 1);
    assert_eq!(report.paths[0].source_root_id, policy.roots[1].id);
    assert!(!report.truncated);
    fs::rename(&roots[1], base.join("former-two"))?;
    assert!(
        missing(
            &probes,
            &read_for(Duration::from_secs(5)),
            &policy,
            saved,
            24 * 1024
        )
        .await
        .is_none()
    );
    fs::create_dir(&roots[1])?;
    assert!(
        missing(
            &probes,
            &read_for(Duration::from_secs(5)),
            &policy,
            saved,
            24 * 1024
        )
        .await
        .is_none()
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_parent_or_root_moved_after_opening_cannot_prove_absence() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
    let base = temp.path().canonicalize()?;
    let path = base.join("root");
    fs::create_dir_all(path.join("parent"))?;
    let root = OpenedDirectory::open(&path)?;
    let parent = root.open_child(OsStr::new("parent"))?;
    fs::rename(path.join("parent"), path.join("former-parent"))?;
    fs::create_dir(path.join("parent"))?;
    assert!(!still_absent(
        &path,
        &root,
        &[("parent".into(), parent, false)],
        OsStr::new("missing"),
        &|| true
    ));
    fs::rename(&path, base.join("former-root"))?;
    fs::create_dir(&path)?;
    assert!(!still_absent(
        &path,
        &root,
        &[],
        OsStr::new("missing"),
        &|| true
    ));
    Ok(())
}

#[test]
fn confirmed_count_and_paths_fit_the_remaining_frame() -> Result<()> {
    let mut locations = (0..131).rev().map(|i| {
        (
            Location {
                index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
                source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([2; 16])),
                path: format!("section-{i:03}"),
            },
            Finding::Missing,
        )
    });
    let report =
        collect_findings(132, 128, 24 * 1024, locations.clone()).context("missing paths")?;
    assert_eq!(report.total, 131);
    assert_eq!(report.paths.len(), 128);
    assert_eq!(report.paths[0].path, "section-000");
    assert_eq!(report.paths[127].path, "section-127");
    assert!(report.truncated);
    let sample = locations.next().unwrap();
    let base = ControlResponse::CatalogMissingExclusions {
        policy_digest: None,
        missing_exclusions: None,
        renamed: None,
    };
    let near_limit = serde_json::to_vec(&base)?.len() + FIELD_BYTES + 55;
    let report = collect_findings(131, 128, field_room(near_limit, &base), locations)
        .context("count fits")?;
    assert!(report.paths.is_empty() && report.truncated);
    let fitted = ControlResponse::CatalogMissingExclusions {
        policy_digest: None,
        missing_exclusions: Some(report),
        renamed: None,
    };
    assert!(serde_json::to_vec(&fitted)?.len() <= near_limit);
    let exact = MissingExclusions {
        total: 1,
        truncated: false,
        paths: vec![sample.0.clone()],
    };
    let bytes = serde_json::to_vec(&exact)?.len();
    assert_eq!(
        collect_findings(1, 128, bytes, [sample.clone()]),
        Some(exact)
    );
    let shortened =
        collect_findings(1, 128, bytes - 1, [sample.clone()]).context("the count fits")?;
    assert!(shortened.paths.is_empty() && shortened.truncated);
    assert!(collect_findings(1, 128, 1, [sample]).is_none());
    assert!(collect_findings(1, 128, 1024, []).is_none());
    Ok(())
}

#[tokio::test]
async fn a_blocked_optional_root_leaves_other_folders_and_required_probes_available() -> Result<()>
{
    let temp = airk_host::test_support::tempdir()?;
    let base = temp.path().canonicalize()?;
    let stalled = base.join("first");
    let healthy = base.join("second");
    fs::create_dir(&stalled)?;
    fs::create_dir(&healthy)?;
    let probes = Arc::new(RootProbes::bounded(4, 2));
    let required = RootProbes::bounded(4, 2);
    let (entered, started) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let held = {
        let probes = probes.clone();
        let stalled = stalled.clone();
        tokio::spawn(async move {
            probes
                .run(&stalled, &read_for(Duration::from_secs(10)), move |_| {
                    let _ = entered.send(());
                    let _ = blocked.recv();
                })
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(5), started).await??;
    let first = policy(
        std::slice::from_ref(&stalled),
        &[(0, "archive", PathScope::Subtree, DenyReason::Trim)],
    );
    let second = policy(
        std::slice::from_ref(&healthy),
        &[(0, "archive", PathScope::Subtree, DenyReason::Trim)],
    );
    let first_digest = root_digest(std::slice::from_ref(&stalled))?;
    let second_digest = root_digest(&[healthy])?;
    let context = read_for(Duration::from_secs(2));
    let stalled_context = read_for(FOLDER_WAIT - POLICY_RECHECK_RESERVE);
    let (first, second, required_answer) = tokio::join!(
        missing(&probes, &stalled_context, &first, first_digest, 1024),
        missing(&probes, &context, &second, second_digest, 1024),
        required.run(&stalled, &context, |_| "required lookup")
    );
    assert!(first.is_none());
    assert_eq!(
        second.context("the second folder answered")?.paths[0].path,
        "archive"
    );
    assert_eq!(required_answer, Some("required lookup"));
    release.send(())?;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), held).await??,
        Some(())
    );
    Ok(())
}

/// One look answers for both reports. A renamed folder is not missing at its old
/// path, one that was undone or deleted is not renamed, and a folder that is not
/// where the last scan met it is only missing.
#[tokio::test]
async fn a_renamed_folder_is_reported_with_its_new_path_and_not_as_missing() -> Result<()> {
    use airk_store::service::registry::catalog::remembered::look;
    let owner = tempfile::tempdir()?;
    let root = owner.path().canonicalize()?.join("source");
    for folder in ["secret", "gone", "stays", "open"] {
        fs::create_dir_all(root.join(folder))?;
    }
    let trim = |path| (0, path, PathScope::Subtree, DenyReason::Trim);
    let policy = policy(
        std::slice::from_ref(&root),
        &[
            trim("secret"),
            trim("gone"),
            trim("stays"),
            (0, "open/file.md", PathScope::Exact, DenyReason::Trim),
        ],
    );
    let list = look(&policy, &[])?.list;
    assert_eq!(list.len(), 3);
    let met_at = |path: &str| {
        let mut list = list.clone();
        list[0].place = airk_core::remembered_folders::FolderPlace::Moved(Some(path.into()));
        list
    };
    let probes = Arc::new(RootProbes::bounded(4, 2));
    let recorded = root_digest(std::slice::from_ref(&root))?;
    fs::rename(root.join("secret"), root.join("open/renamed"))?;
    fs::remove_dir(root.join("gone"))?;
    let observe = async |list: Vec<RememberedFolder>, recorded| -> Result<_> {
        let context = read_for(Duration::from_secs(20));
        let (missing, renamed) =
            observe_folder(&probes, &context, &policy, list, recorded, 16 * 1024).await;
        let paths =
            |found: Vec<Location>| -> Vec<String> { found.into_iter().map(|at| at.path).collect() };
        Ok((
            missing.map(|found| paths(found.paths)),
            renamed.map(|found| {
                assert!(!found.truncated);
                let folders = found.folders.into_iter();
                folders
                    .map(|folder| (folder.from.path, folder.to))
                    .collect::<Vec<_>>()
            }),
        ))
    };
    let named = |to: &str| Some(vec![("secret".to_owned(), to.to_owned())]);
    let missing = |paths: &[&str]| Some(paths.iter().map(|&path| path.to_owned()).collect());

    let now = observe(met_at("open/renamed"), Some(recorded)).await?;
    assert_eq!(
        now,
        (missing(&["gone", "open/file.md"]), named("open/renamed"))
    );
    // Nothing is known about missing paths before a scan of this folder.
    let now = observe(met_at("open/renamed"), None).await?;
    assert_eq!(now, (None, named("open/renamed")));
    // Between a rename and the next scan, its new path is not known.
    let now = observe(met_at("before"), Some(recorded)).await?;
    assert_eq!(now, (missing(&["gone", "open/file.md", "secret"]), None));
    fs::rename(root.join("open/renamed"), root.join("secret"))?;
    let now = observe(met_at("open/renamed"), Some(recorded)).await?;
    assert_eq!(now, (missing(&["gone", "open/file.md"]), None));
    Ok(())
}

/// The note that says why the updates are paused does not depend on how many
/// excluded paths are missing. It takes its entry from them.
#[tokio::test]
async fn many_missing_paths_leave_the_folder_that_pauses_the_updates_named() -> Result<()> {
    use airk_core::remembered_folders::FolderNumber;
    use airk_store::service::registry::catalog::remembered::look;
    let owner = tempfile::tempdir()?;
    let root = owner.path().canonicalize()?.join("source");
    fs::create_dir_all(root.join("zz"))?;
    let gone: Vec<_> = (0..MAX_MISSING_EXCLUSION_PATHS + 2)
        .map(|n| format!("gone-{n:03}.md"))
        .collect();
    let mut rules: Vec<_> = gone
        .iter()
        .map(|path| (0, path.as_str(), PathScope::Exact, DenyReason::Trim))
        .collect();
    rules.push((0, "zz", PathScope::Subtree, DenyReason::Trim));
    let policy = policy(std::slice::from_ref(&root), &rules);
    // The source folder was replaced since, and its copy has no folder there.
    let mut list = look(&policy, &[])?.list;
    list[0].source = FolderNumber::new(1, Some(1));
    fs::remove_dir(root.join("zz"))?;
    let probes = Arc::new(RootProbes::bounded(4, 2));
    let recorded = root_digest(std::slice::from_ref(&root))?;
    let observe = async |room: usize| {
        let context = read_for(Duration::from_secs(20));
        let list = list.clone();
        observe_folder(&probes, &context, &policy, list, Some(recorded), room).await
    };
    let (missing, renamed) = observe(MAX_FRAME_BYTES).await;
    let missing = missing.context("the missing paths")?;
    assert_eq!((missing.total, missing.paths.len()), (130, 127));
    assert!(missing.truncated);
    let renamed = renamed.context("the pause")?;
    assert_eq!((renamed.unplaced_total, renamed.unplaced.len()), (1, 1));
    assert_eq!(renamed.unplaced[0].path, "zz");
    assert!(!renamed.truncated);
    // Both notes together keep to a room that the paths alone would fill.
    let (missing, renamed) = observe(2_048).await;
    let missing = missing.context("the missing paths")?;
    let renamed = renamed.context("the pause")?;
    assert_eq!((missing.total, renamed.unplaced.len()), (130, 1));
    assert!((1..127).contains(&missing.paths.len()));
    let bytes = serde_json::to_vec(&missing)?.len() + serde_json::to_vec(&renamed)?.len();
    assert!(bytes + ",\"renamed\":".len() <= 2_048, "{bytes}");
    Ok(())
}

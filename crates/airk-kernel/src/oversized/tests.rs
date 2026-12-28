// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    generated_files::{KeptClass, KeptFolder, KeptFolders},
    index_catalog::PathScope,
    source_policy::DenyReason,
};
use airk_ipc::test_support::PrivateTempDir;
use std::fs;

struct Folder {
    _owner: PrivateTempDir,
    kernel: Kernel,
    /// The canonical path of the additional source folder `docs`.
    docs: String,
}

fn write(root: &std::path::Path, path: &str, text: &str) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().context("fixture parent")?)?;
    fs::write(path, text)?;
    Ok(())
}

/// 230 bytes in 8 files: `src` 30 in 2, `runs` 100 in 2 and `notes` 10 in 1 in
/// the first folder, and `old` 80 in 2 and `guide.txt` 10 in 1 in the second.
fn folder() -> Result<Folder> {
    let owner = PrivateTempDir::outside_checkout()?;
    let base = owner.path().canonicalize()?;
    let (root, docs, data) = (base.join("one"), base.join("two"), base.join("data"));
    for (path, bytes) in [
        ("src/a.txt", 20),
        ("src/b.txt", 10),
        ("runs/1/a.txt", 50),
        ("runs/2/a.txt", 50),
        ("notes/a.txt", 10),
    ] {
        write(&root, path, &"x".repeat(bytes))?;
    }
    for (path, bytes) in [("old/a.txt", 40), ("old/b.txt", 40), ("guide.txt", 10)] {
        write(&docs, path, &"y".repeat(bytes))?;
    }
    fs::create_dir(&data)?;
    let kernel = Kernel::open(&root, Some(data))?;
    kernel.configure_vectors(false)?;
    kernel.add_root("docs", &docs)?;
    Ok(Folder {
        docs: docs.to_str().context("UTF-8 fixture")?.to_owned(),
        kernel,
        _owner: owner,
    })
}

impl Folder {
    /// Index with these limits, and what to leave out after it failed.
    fn failed(&self, limits: ScanLimits) -> Result<(SizeLimit, Vec<OversizedFolder>)> {
        self.kernel.configure_scan_limits(limits)?;
        let error = self.kernel.index().err().context("the folder fits")?;
        let code = crate::diagnostics::indexing_failure_code(&error).context("no code")?;
        let limit = exceeded_limit(&code).context("another failure")?;
        let found = self.kernel.folders_over_size_limits(limit)?;
        assert!(!found.generated_files, "none of them is a generated file");
        Ok((limit, found.folders))
    }

    fn policy(&self, reason: DenyReason, path: &str) -> Result<SourcePolicy> {
        let mut policy = self.kernel.policy_without_exclusions()?;
        policy.denies = vec![airk_core::source_policy::DenyRule {
            source_root_id: policy.roots[0].id,
            kind: PathScope::Subtree,
            path: path.into(),
            rule_id: airk_core::index_catalog::DenyId::from_identity(Incarnation::from_bytes(
                [1; 16],
            )),
            reason,
            created_epoch: CatalogRevision::INITIAL,
            size: None,
        }];
        Ok(policy)
    }

    /// The user's choices about generated files. `kept` gets the source folders.
    fn choose(&self, on: bool, kept: impl Fn(&[SourceRoot]) -> Vec<KeptFolders>) -> Result<()> {
        let kernel = &self.kernel;
        let data = kernel.data_root.canonicalize()?;
        let mut policy = kernel.policy_without_exclusions()?;
        policy.owner_binding = airk_core::service::ProjectRegistration::new(
            kernel.root_id(),
            data.to_str().context("UTF-8 fixture")?.into(),
            kernel.collection.clone(),
        )?
        .binding;
        policy.generated_files = Some(GeneratedFilesChoices {
            on,
            kept: kept(&policy.roots),
            ..GeneratedFilesChoices::turned_on()
        });
        kernel.apply_source_policy(&policy, Incarnation::from_bytes([9; 16]))?;
        Ok(())
    }
}

fn limits() -> ScanLimits {
    ScanLimits::default()
}

fn left_out(folders: &[OversizedFolder]) -> Vec<(&str, &str, SizeExclusion)> {
    folders
        .iter()
        .map(|folder| (folder.source.as_str(), folder.path.as_str(), folder.size))
        .collect()
}

#[test]
fn a_scan_over_the_source_size_names_the_folder_to_leave_out() -> Result<()> {
    let folder = folder()?;
    let (limit, found) = folder.failed(ScanLimits {
        corpus_bytes: 150,
        ..limits()
    })?;
    assert_eq!(limit, SizeLimit::SourceBytes);
    let expected = SizeExclusion {
        limit: SizeLimit::SourceBytes,
        allowed: 150,
        measured: 230,
        source_bytes: 80,
        files: 2,
        extracted_bytes: None,
    };
    // 80 too many. `old` holds exactly that and `runs` holds 100.
    assert_eq!(left_out(&found), [(folder.docs.as_str(), "old", expected)]);
    Ok(())
}

#[test]
fn a_scan_over_the_file_limit_names_the_folder_to_leave_out() -> Result<()> {
    let folder = folder()?;
    for name in ["c", "d", "e", "f"] {
        write(&folder.kernel.root, &format!("notes/{name}.txt"), "")?;
    }
    let (limit, found) = folder.failed(ScanLimits {
        files: 8,
        ..limits()
    })?;
    assert_eq!(limit, SizeLimit::Files);
    let expected = SizeExclusion {
        limit: SizeLimit::Files,
        allowed: 8,
        measured: 12,
        source_bytes: 10,
        files: 5,
        extracted_bytes: None,
    };
    let owner = folder.kernel.root_id();
    assert_eq!(left_out(&found), [(owner.as_str(), "notes", expected)]);
    Ok(())
}

/// The extracted text of a file depends on its format, so the expected sizes
/// come from an index of the same files that was allowed to complete.
#[test]
fn a_scan_over_the_extracted_size_names_the_folder_to_leave_out() -> Result<()> {
    let folder = folder()?;
    folder.kernel.configure_scan_limits(limits())?;
    folder.kernel.index()?;
    let stored = folder.kernel.store.plain_read()?.artifacts()?;
    assert_eq!(stored.len(), 8);
    let extracted = |prefix: &str| -> u64 {
        let below = stored.iter().filter(|(path, _)| path.starts_with(prefix));
        below.map(|(_, file)| file.extracted_bytes() as u64).sum()
    };
    let (total, old) = (extracted(""), extracted("@docs/old/"));
    assert!(old > extracted("src/") && old > extracted("notes/"));
    let (limit, found) = folder.failed(ScanLimits {
        extracted_bytes: usize::try_from(total - old)?,
        ..limits()
    })?;
    assert_eq!(limit, SizeLimit::ExtractedBytes);
    let expected = SizeExclusion {
        limit: SizeLimit::ExtractedBytes,
        allowed: total - old,
        measured: total,
        source_bytes: 80,
        files: 2,
        extracted_bytes: Some(old),
    };
    assert_eq!(left_out(&found), [(folder.docs.as_str(), "old", expected)]);
    Ok(())
}

/// While another program holds a file, a scan counts what the index still has
/// of it. A measurement without it finds that the folder fits and names nothing,
/// after a failure that then comes back.
#[test]
fn a_file_in_use_counts_with_what_the_index_holds_of_it() -> Result<()> {
    for by_text in [true, false] {
        let folder = folder()?;
        folder.kernel.configure_scan_limits(limits())?;
        folder.kernel.index()?;
        let stored = folder.kernel.store.plain_read()?.artifacts()?;
        let sizes = |size: fn(&Artifact) -> usize| -> usize { stored.values().map(size).sum() };
        // One byte too many with the held file, and far below without it.
        let small = if by_text {
            ScanLimits {
                extracted_bytes: sizes(Artifact::extracted_bytes) - 1,
                ..limits()
            }
        } else {
            ScanLimits {
                corpus_bytes: sizes(|file| file.bytes) - 1,
                ..limits()
            }
        };
        let _held = airk_ingest::inject_in_use(&folder.kernel.root.join("runs/1/a.txt"));
        let (limit, found) = folder.failed(small)?;
        assert_eq!(limit == SizeLimit::ExtractedBytes, by_text);
        let [chosen] = found.as_slice() else {
            anyhow::bail!("one folder is enough: {found:?}");
        };
        assert_eq!(chosen.size.measured, chosen.size.allowed + 1);
    }
    Ok(())
}

#[test]
fn a_folder_that_fits_by_now_or_that_nothing_helps_names_nothing() -> Result<()> {
    let folder = folder()?;
    let small = ScanLimits {
        corpus_bytes: 150,
        ..limits()
    };
    folder.kernel.configure_scan_limits(small)?;
    assert!(folder.kernel.index().is_err());
    fs::remove_dir_all(folder.kernel.root.join("runs"))?;
    let nothing = SizeAdjustment::default();
    let after = |limit| folder.kernel.folders_over_size_limits(limit);
    assert_eq!(
        after(SizeLimit::SourceBytes)?,
        nothing,
        "130 bytes are left"
    );
    // One file in the source folder itself is over the limit alone.
    write(&folder.kernel.root, "all.txt", &"z".repeat(200))?;
    assert_eq!(after(SizeLimit::SourceBytes)?, nothing);
    Ok(())
}

/// One job cannot store 60 exclusions, so the folder that holds them all goes.
#[test]
fn a_choice_that_one_job_cannot_store_is_not_made() -> Result<()> {
    let folder = folder()?;
    for run in 10..70 {
        write(
            &folder.kernel.root,
            &format!("logs/{run}/raw/a.txt"),
            "0123456789",
        )?;
        write(&folder.kernel.root, &format!("logs/{run}/note.txt"), "n")?;
    }
    // 890 bytes. Without every `raw` 290 stay, and without `logs` 230.
    let (_, found) = folder.failed(ScanLimits {
        corpus_bytes: 320,
        ..limits()
    })?;
    let paths = found.iter().map(|folder| &*folder.path);
    assert_eq!(paths.collect::<Vec<_>>(), ["logs"]);
    Ok(())
}

/// The walk ends before it has seen all names, and what it saw is too large.
#[test]
fn an_unfinished_measurement_names_nothing() -> Result<()> {
    let folder = folder()?;
    let after = |discovery_entries| {
        folder.kernel.configure_scan_limits(ScanLimits {
            corpus_bytes: 70,
            discovery_entries,
            ..limits()
        })?;
        folder
            .kernel
            .folders_over_size_limits(SizeLimit::SourceBytes)
    };
    assert!(!after(1000)?.is_empty());
    assert!(after(9)?.is_empty());
    Ok(())
}

#[test]
fn what_the_user_excluded_is_not_measured_and_not_named_again() -> Result<()> {
    let folder = folder()?;
    let policy = folder.policy(DenyReason::Trim, "runs/1")?;
    let (sizes, _) = folder
        .kernel
        .source_sizes(
            limits(),
            AllowedSize {
                source_bytes: 10,
                files: 1,
                extracted_bytes: 1,
            },
            Some(&policy).into(),
        )?
        .context("measured completely")?;
    assert_eq!(sizes.total().source_bytes, 180);
    let (extracted, _) = folder
        .kernel
        .extracted_sizes(limits(), Some(&policy).into())?;
    assert_eq!(extracted.total().source_bytes, 180);
    assert_eq!(extracted.total().files, 7);
    Ok(())
}

/// Only two folders together are enough. The one that would help most is kept,
/// by itself or because of a folder in it, so the search must not begin with it.
#[test]
fn what_the_user_keeps_never_stands_in_the_way_of_another_choice() -> Result<()> {
    let runs = |root| {
        let path = "runs".into();
        KeptFolders::Folder(KeptFolder { root, path })
    };
    let ones = |root| {
        let (parent, name) = (String::new(), "1".into());
        KeptFolders::Class(KeptClass { root, parent, name })
    };
    type Kept = fn(SourceRootId) -> KeptFolders;
    let cases: [(Kept, _); 2] = [(runs, ["old", "src"]), (ones, ["old", "runs/2"])];
    for (kept, others) in cases {
        let folder = folder()?;
        folder.choose(true, |roots| {
            let owner = roots.iter().find(|root| root.owner);
            owner.map(|root| kept(root.id)).into_iter().collect()
        })?;
        folder.kernel.configure_scan_limits(limits())?;
        folder.kernel.index()?;
        let stored = folder.kernel.store.plain_read()?.artifacts()?;
        let text: usize = stored.values().map(Artifact::extracted_bytes).sum();
        for small in [
            ScanLimits {
                corpus_bytes: 230 - 100,
                ..limits()
            },
            ScanLimits {
                extracted_bytes: text - 100,
                ..limits()
            },
        ] {
            let (limit, found) = folder.failed(small)?;
            let mut paths: Vec<_> = found.iter().map(|folder| &*folder.path).collect();
            paths.sort_unstable();
            assert_eq!(paths, others, "{limit:?}");
        }
    }
    Ok(())
}

/// The sizes per folder are the same, whichever way they were measured.
#[test]
fn both_measurements_count_the_same_files_under_the_same_folders() -> Result<()> {
    let folder = folder()?;
    write(&folder.kernel.root, "@other/file.txt", "own folder")?;
    let tight = AllowedSize {
        source_bytes: 10,
        files: 1,
        extracted_bytes: 1,
    };
    let none = SourceRules::default();
    let names = folder.kernel.source_sizes(limits(), tight, none.clone())?;
    let (names, _) = names.context("measured completely")?;
    let (text, _) = folder.kernel.extracted_sizes(limits(), none)?;
    let sizes = |tree: &FolderTree| -> Vec<(String, String, u64, u64)> {
        let first = tree.first_level().into_iter();
        first
            .map(|folder| {
                let size = folder.size;
                (folder.source, folder.path, size.source_bytes, size.files)
            })
            .collect()
    };
    assert_eq!(sizes(&names).len(), 5);
    assert_eq!(sizes(&names), sizes(&text));
    Ok(())
}

/// A service that stops must not wait for a measurement.
#[test]
fn a_stopping_service_ends_both_measurements() -> Result<()> {
    let folder = folder()?;
    let small = ScanLimits {
        corpus_bytes: 150,
        extracted_bytes: 150,
        ..limits()
    };
    folder.kernel.configure_scan_limits(small)?;
    let scope = crate::service_execution::ExecutionScope::new();
    let _bound = scope.bind_thread();
    for limit in [SizeLimit::SourceBytes, SizeLimit::ExtractedBytes] {
        assert!(!folder.kernel.folders_over_size_limits(limit)?.is_empty());
    }
    scope.drain();
    let allowed = AllowedSize {
        source_bytes: 150,
        files: 100,
        extracted_bytes: 150,
    };
    let kernel = &folder.kernel;
    for stopped in [
        kernel.source_sizes(small, allowed, None.into()).err(),
        kernel.extracted_sizes(small, None.into()).err(),
        kernel
            .folders_over_size_limits(SizeLimit::SourceBytes)
            .err(),
    ] {
        let stopped = stopped.context("measured to the end")?;
        assert!(
            stopped
                .chain()
                .any(|cause| cause.is::<crate::service_execution::Draining>()),
            "{stopped:#}"
        );
    }
    Ok(())
}

#[test]
fn only_the_three_size_failures_ask_for_a_measurement() {
    for (code, limit) in [
        (
            "index_scan_sources_source_byte_limit_exceeded",
            Some(SizeLimit::SourceBytes),
        ),
        (
            "index_scan_sources_extracted_byte_limit_exceeded",
            Some(SizeLimit::ExtractedBytes),
        ),
        (
            "index_scan_sources_source_file_limit_exceeded",
            Some(SizeLimit::Files),
        ),
        ("index_scan_sources_failed", None),
        ("source_unavailable", None),
    ] {
        assert_eq!(exceeded_limit(code), limit, "{code}");
    }
}

/// Before a change of the exclusions is made, the user learns whether the
/// folder then fits. This counts as the next scan would, with the limits that
/// this index has.
#[test]
fn a_reviewed_change_of_the_exclusions_is_measured_like_the_next_scan() -> Result<()> {
    let folder = folder()?;
    let root = std::path::Path::new(&folder.docs).with_file_name("one");
    // The index as the service registers it.
    let data = root.with_file_name("service-data");
    fs::create_dir(&data)?;
    Kernel::open_service_collection(&root, Some(data.clone()), "one")?.configure_scan_limits(
        ScanLimits {
            corpus_bytes: 150,
            ..limits()
        },
    )?;
    let registration = crate::service_projects::registration(&root, &data, "one")?;
    let measured = |policy: &SourcePolicy| {
        let check = crate::setup_preview::size_check_with(
            &registration,
            policy,
            Default::default(),
            std::time::Duration::from_secs(120),
            &|| false,
        );
        serde_json::to_value(check.size)
    };
    let limits = serde_json::json!({"source_bytes": 150, "files": 100_000});
    assert_eq!(
        measured(&folder.policy(DenyReason::Trim, "runs")?)?,
        serde_json::json!({"state": "fits", "limits": limits,
            "measured": {"source_bytes": 130, "files": 6}})
    );
    // 70 too many, and `old` holds 80.
    let over = measured(&folder.policy(DenyReason::Trim, "notes")?)?;
    assert_eq!(over["state"], "over");
    assert_eq!(
        over["measured"],
        serde_json::json!({"source_bytes": 220, "files": 7})
    );
    assert_eq!(
        over["suggested"],
        serde_json::json!([{"source": folder.docs, "path": "old", "source_bytes": 80, "files": 2}])
    );
    // Without its index the limits are not known, so nothing is claimed.
    let mut missing = registration.clone();
    missing.collection = "other".into();
    let check = crate::setup_preview::size_check_with(
        &missing,
        &folder.policy(DenyReason::Trim, "runs")?,
        Default::default(),
        std::time::Duration::from_secs(120),
        &|| false,
    );
    assert_eq!(serde_json::to_value(check.size)?["state"], "unavailable");
    Ok(())
}

/// `folder()` with 60 generated logs of 10 bytes in `out/calls`, so 830 bytes in
/// 68 files.
fn with_logs() -> Result<Folder> {
    let folder = folder()?;
    for at in 0..60 {
        let name = format!("out/calls/call-20260303T1015{at:02}.{at:03}.json");
        write(&folder.kernel.root, &name, "{\"a\":123}\n")?;
    }
    Ok(folder)
}

/// After the limit was exceeded by `limits`.
fn adjusted(folder: &Folder, limits: ScanLimits) -> Result<SizeAdjustment> {
    folder.kernel.configure_scan_limits(limits)?;
    let error = folder.kernel.index().err().context("the folder fits")?;
    let code = crate::diagnostics::indexing_failure_code(&error).context("no code")?;
    let limit = exceeded_limit(&code).context("another failure")?;
    folder.kernel.folders_over_size_limits(limit)
}

/// The setting that Setup writes for a new index.
fn turn_on_by_default(folder: &Folder) -> Result<()> {
    let path = folder.kernel.store.directory().join("generated-files.json");
    fs::write(path, br#"{"schema":1,"rule":1}"#)?;
    Ok(())
}

#[test]
fn an_older_index_over_a_limit_first_leaves_out_its_generated_files() -> Result<()> {
    for limits in [
        ScanLimits {
            corpus_bytes: 250,
            ..limits()
        },
        ScanLimits {
            files: 20,
            ..limits()
        },
        ScanLimits {
            extracted_bytes: 700,
            ..limits()
        },
    ] {
        let found = adjusted(&with_logs()?, limits)?;
        assert!(found.generated_files);
        assert_eq!(found.folders, [], "without the logs everything fits");
    }
    Ok(())
}

#[test]
fn folders_go_as_well_only_if_leaving_out_generated_files_is_not_enough() -> Result<()> {
    let folder = with_logs()?;
    let small = ScanLimits {
        corpus_bytes: 150,
        ..limits()
    };
    let found = adjusted(&folder, small)?;
    assert!(found.generated_files);
    let expected = SizeExclusion {
        limit: SizeLimit::SourceBytes,
        allowed: 150,
        measured: 230,
        source_bytes: 80,
        files: 2,
        extracted_bytes: None,
    };
    assert_eq!(
        left_out(&found.folders),
        [(folder.docs.as_str(), "old", expected)]
    );
    // One file alone is over the limit, so nothing helps and nothing changes.
    write(&folder.kernel.root, "all.txt", &"z".repeat(200))?;
    assert_eq!(adjusted(&folder, small)?, SizeAdjustment::default());
    Ok(())
}

/// The folder shrank after the scan failed, so the index can keep everything
/// that it only suggests to leave out.
#[test]
fn an_older_index_that_fits_again_keeps_its_generated_files() -> Result<()> {
    let small = |corpus_bytes, files| ScanLimits {
        corpus_bytes,
        files,
        ..limits()
    };
    for (limits, limit) in [
        (small(780, 100), SizeLimit::SourceBytes),
        (small(10_000, 67), SizeLimit::Files),
    ] {
        let folder = with_logs()?;
        assert!(adjusted(&folder, limits)?.generated_files);
        fs::remove_file(folder.kernel.root.join("runs/1/a.txt"))?;
        assert_eq!(
            folder.kernel.folders_over_size_limits(limit)?,
            SizeAdjustment::default(),
            "780 bytes in 67 files are left"
        );
        // One byte in one file more is too many again.
        write(&folder.kernel.root, "more.txt", "x")?;
        assert!(
            folder
                .kernel
                .folders_over_size_limits(limit)?
                .generated_files
        );
    }
    Ok(())
}

#[test]
fn a_rule_that_is_on_or_that_the_user_turned_off_is_not_turned_on() -> Result<()> {
    let small = ScanLimits {
        corpus_bytes: 150,
        ..limits()
    };
    let folder = with_logs()?;
    turn_on_by_default(&folder)?;
    let found = adjusted(&folder, small)?;
    assert!(!found.generated_files, "it was on already");
    assert_eq!(found.folders.len(), 1);
    assert_eq!(found.folders[0].path, "old");

    let folder = with_logs()?;
    turn_on_by_default(&folder)?;
    folder.choose(false, |_| vec![])?;
    let found = adjusted(
        &folder,
        ScanLimits {
            corpus_bytes: 250,
            ..limits()
        },
    )?;
    assert!(!found.generated_files, "the user turned it off");
    let paths = found.folders.iter().map(|folder| &*folder.path);
    assert_eq!(paths.collect::<Vec<_>>(), ["out"]);
    Ok(())
}

#[test]
fn refresh_after_applying_an_exclusion_preserves_git_checkout_sources() -> Result<()> {
    use crate::RefreshRequest;
    use std::path::Path;

    use airk_core::{
        identity::Incarnation,
        index_catalog::{CatalogRevision, DenyId, PathScope},
        service::ProjectRegistration,
        source_policy::{DenyReason, DenyRule},
    };
    use std::fs;

    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let git = |directory: &Path, args: &[&str]| -> Result<()> {
        let output = std::process::Command::new("git")
            .current_dir(directory)
            .env("GIT_CONFIG_GLOBAL", base.join("fixture.gitconfig"))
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
                "protocol.file.allow=always",
            ])
            .args(args)
            .output()?;
        anyhow::ensure!(
            output.status.success(),
            "fixture Git command failed: {:?}: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    };
    git(&base, &["init", "-q", "origin"])?;
    let origin = base.join("origin");
    let origin_text = origin.to_str().context("Git fixture path")?;
    let origin_url = origin_text
        .strip_prefix(r"\\?\")
        .unwrap_or(origin_text)
        .replace('\\', "/");
    git(&origin, &["commit", "-q", "--allow-empty", "-m", "Fixture"])?;
    git(&base, &["clone", "--bare", "origin", "bare.git"])?;
    let bare = base.join("bare.git");
    git(&bare, &["worktree", "add", "--detach", "../next-to-bare"])?;
    git(&bare, &["worktree", "add", "--detach", "main"])?;
    git(&bare, &["worktree", "add", "--detach", "automatic"])?;
    git(
        &bare,
        &["worktree", "add", "--detach", "../worktree-config"],
    )?;
    git(&bare, &["config", "extensions.worktreeConfig", "true"])?;
    git(
        &base.join("worktree-config"),
        &["config", "--worktree", "fixture.setting", "true"],
    )?;
    git(&origin, &["worktree", "add", "--detach", ".git/wt/a"])?;
    git(&origin, &["worktree", "add", "--detach", ".worktrees/a"])?;
    git(
        &origin,
        &["worktree", "add", "--detach", ".claude/worktrees/a"],
    )?;
    git(&origin, &["worktree", "add", "--detach", "../linked"])?;

    fs::create_dir(base.join("hub"))?;
    let hub = base.join("hub");
    git(&hub, &["clone", "--bare", "../origin", ".bare"])?;
    fs::write(hub.join(".git"), "gitdir: ./.bare\n")?;
    git(&hub, &["worktree", "add", "--detach", "main"])?;
    git(
        &hub.join("main"),
        &["submodule", "add", &origin_url, "module"],
    )?;
    fs::create_dir(base.join("custom"))?;
    let custom = base.join("custom");
    git(&custom, &["clone", "--bare", "../origin", "control"])?;
    fs::write(custom.join(".git"), "gitdir: ./control\n")?;

    git(&base, &["init", "-q", "container"])?;
    let container = base.join("container");
    git(&container, &["submodule", "add", &origin_url, "module"])?;
    git(
        &container.join("module"),
        &["worktree", "add", "--detach", "../../module-checkout"],
    )?;

    let linked = base.join("linked");
    git(&linked, &["submodule", "add", &origin_url, "module"])?;
    git(
        &linked.join("module"),
        &[
            "worktree",
            "add",
            "--detach",
            "../../linked-module-checkout",
        ],
    )?;
    git(
        &linked,
        &["sparse-checkout", "set", "--no-cone", "/module/"],
    )?;

    fs::create_dir(bare.join("main").join("src"))?;
    fs::write(bare.join(".airkignore"), b"by-airk.md\n")?;
    fs::write(bare.join(".ignore"), b"by-ignore.md\n")?;
    for (number, relative) in [
        "bare.git/main",
        "bare.git/main/src",
        "bare.git/automatic",
        "origin/.git/wt/a",
        "next-to-bare",
        "worktree-config",
        "origin/.worktrees/a",
        "origin/.claude/worktrees/a",
        "hub",
        "hub/main",
        "hub/main/module",
        "custom",
        "container/module",
        "module-checkout",
        "linked/module",
        "linked-module-checkout",
    ]
    .into_iter()
    .enumerate()
    {
        let root = base.join(relative).canonicalize()?;
        let data = base.join(format!("data-{number}"));
        fs::create_dir(&data)?;
        fs::create_dir(root.join("blocked"))?;
        fs::write(root.join("public.rs"), b"pub fn retained() {}\n")?;
        let automatic = relative == "bare.git/automatic";
        let private = format!(
            "pub fn excluded() {{}}\n// {}\n",
            "size ".repeat(if automatic { 512 } else { 1 })
        );
        fs::write(root.join("blocked/private.rs"), private)?;
        let inherited_ignores = ["by-airk.md", "by-ignore.md"];
        if relative.starts_with("bare.git/") {
            for name in inherited_ignores {
                fs::write(root.join(name), b"# This file should stay out\n")?;
            }
        }

        let collection = format!("checkout-{number}");
        let kernel = Kernel::open_service_collection(&root, Some(data.clone()), &collection)?;
        kernel.configure_vectors(false)?;
        kernel.index_service_sources()?;
        let artifacts = kernel.store.plain_read()?.artifacts()?;
        assert!(artifacts.contains_key("public.rs"), "{relative}");
        assert!(artifacts.contains_key("blocked/private.rs"), "{relative}");
        for name in inherited_ignores {
            assert!(
                !artifacts.contains_key(name),
                "{relative}, before policy: {name}"
            );
        }

        let mut policy = kernel.policy_without_exclusions()?;
        policy.owner_binding = ProjectRegistration::new(
            kernel.root_id(),
            data.canonicalize()?
                .to_str()
                .context("fixture data root")?
                .into(),
            collection,
        )?
        .binding;
        let size = if automatic {
            kernel.configure_scan_limits(ScanLimits {
                corpus_bytes: 512,
                ..limits()
            })?;
            let error = kernel
                .index_service_sources()
                .expect_err("the fixture exceeds its size limit");
            let code =
                crate::diagnostics::indexing_failure_code(&error).context("no failure code")?;
            let exceeded = exceeded_limit(&code).context("expected a size limit")?;
            let adjustment = kernel.folders_over_size_limits(exceeded)?;
            assert_eq!(adjustment.folders.len(), 1);
            assert_eq!(adjustment.folders[0].path, "blocked");
            Some(adjustment.folders[0].size)
        } else {
            None
        };
        policy.denies.push(DenyRule {
            source_root_id: policy.roots[0].id,
            kind: PathScope::Subtree,
            path: "blocked".into(),
            rule_id: DenyId::from_identity(Incarnation::from_bytes([23; 16])),
            reason: if automatic {
                DenyReason::Size
            } else {
                DenyReason::Trim
            },
            created_epoch: CatalogRevision::INITIAL,
            size,
        });
        kernel.apply_source_policy(&policy, Incarnation::from_bytes([24; 16]))?;
        assert!(
            !kernel
                .store
                .plain_read()?
                .artifacts()?
                .contains_key("blocked/private.rs"),
            "{relative}"
        );

        for explicit in [false, true] {
            kernel.refresh_service_sources(RefreshRequest {
                explicit,
                ..Default::default()
            })?;
            let artifacts = kernel.store.plain_read()?.artifacts()?;
            for name in inherited_ignores {
                assert!(
                    !artifacts.contains_key(name),
                    "{relative}, explicit={explicit}: {name}"
                );
            }
            assert!(
                artifacts.contains_key("public.rs"),
                "{relative}, explicit={explicit}"
            );
            assert!(
                !artifacts.contains_key("blocked/private.rs"),
                "{relative}, explicit={explicit}"
            );
        }
    }
    Ok(())
}

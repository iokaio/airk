// SPDX-License-Identifier: Apache-2.0
use super::super::{io, writer_test_support::Editable};
use super::*;

#[test]
fn config_retained_available_bytes_widens_native_fields_and_refuses_overflow() {
    // Darwin's available-block field is u32 while the fragment size is u64.
    let native_blocks: u32 = 6_000_000;
    let native_fragment: u64 = 8192;
    assert_eq!(
        platform::checked_available_bytes(u128::from(native_blocks), u128::from(native_fragment))
            .unwrap(),
        49_152_000_000
    );
    assert_eq!(
        platform::checked_available_bytes(u128::from(u64::MAX), 1).unwrap(),
        u64::MAX
    );
    assert_eq!(platform::checked_available_bytes(0, u128::MAX).unwrap(), 0);
    for (blocks, fragment) in [(u128::from(u64::MAX), 2), (u128::MAX, 2)] {
        let error = platform::checked_available_bytes(blocks, fragment).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Other);
        assert_eq!(error.to_string(), "available disk count overflow");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn config_retained_available_bytes_observes_actual_pinned_apfs_directory() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let parent = fixture.path().join("disk-observation");
    airk_ipc::endpoint::prepare_root(&parent).unwrap();
    let parent = fs::canonicalize(parent).unwrap();
    let directory = OpenedDirectory::open(&parent).unwrap();
    // Exercise the actual fstatvfs fields without assuming a free-space floor
    // or comparing changing disk-space snapshots.
    let _available: u64 = platform::available_bytes(&directory, &parent).unwrap();
}

fn one_receipt(parent: &Path) -> (PathBuf, Receipt) {
    let root = parent.join(".airk/agent-edits/v1");
    let paths: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    assert_eq!(paths.len(), 1);
    let receipt = Receipt::decode(&fs::read(paths[0].join("receipt.json")).unwrap()).unwrap();
    (paths[0].clone(), receipt)
}

fn retained_path(directory: &Path, receipt: &Receipt) -> PathBuf {
    directory.join(if receipt.primitive == Primitive::ReplaceFile {
        "before"
    } else {
        "prepared"
    })
}

#[test]
fn config_retained_writer_publishes_exact_bytes_and_retains_the_actual_original_object() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let original = airk_process::directory::identity(&File::open(&path).unwrap()).unwrap();
    assert!(
        io::edit_file_for(
            Operation::Connect,
            &path,
            Some(fixture.path()),
            false,
            |_| Ok("prepared\n".into())
        )
        .unwrap()
        .changed
    );
    assert_eq!(fs::read(&path).unwrap(), b"prepared\n");
    let (directory, receipt) = one_receipt(fixture.path());
    assert_eq!(receipt.state, State::PublishedRetained);
    assert_eq!(receipt.operation, Operation::Connect);
    assert_eq!(
        fs::read(retained_path(&directory, &receipt)).unwrap(),
        b"original\n"
    );
    let retained = airk_process::directory::identity(
        &File::open(retained_path(&directory, &receipt)).unwrap(),
    )
    .unwrap();
    assert_eq!(
        original, retained,
        "retain the original object, not a copied before-image"
    );
}

#[test]
fn config_retained_writer_keeps_in_place_concurrent_bytes_and_reports_published_conflict() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let result = io::with_before_publish(
        |path| fs::write(path, b"concurrent\n").unwrap(),
        || {
            io::edit_file_for(
                Operation::Repair,
                &path,
                Some(fixture.path()),
                false,
                |_| Ok("prepared\n".into()),
            )
        },
    );
    assert_eq!(result.unwrap_err().kind, EditFailureKind::ConflictRetained);
    assert_eq!(fs::read(&path).unwrap(), b"prepared\n");
    let (directory, receipt) = one_receipt(fixture.path());
    assert_eq!(receipt.state, State::ConflictRetained);
    assert_eq!(
        fs::read(retained_path(&directory, &receipt)).unwrap(),
        b"concurrent\n"
    );
}

#[test]
fn config_retained_writer_keeps_atomic_editor_replacement_and_reports_conflict() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let result = io::with_before_publish(
        |path| {
            let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap()).unwrap();
            file.write_all(b"editor replacement\n").unwrap();
            file.as_file().sync_all().unwrap();
            file.persist(path).unwrap();
        },
        || {
            io::edit_file_for(
                Operation::Remove,
                &path,
                Some(fixture.path()),
                false,
                |_| Ok("prepared\n".into()),
            )
        },
    );
    assert_eq!(result.unwrap_err().kind, EditFailureKind::ConflictRetained);
    assert_eq!(fs::read(&path).unwrap(), b"prepared\n");
    let (directory, receipt) = one_receipt(fixture.path());
    assert_eq!(receipt.state, State::ConflictRetained);
    assert_eq!(
        fs::read(retained_path(&directory, &receipt)).unwrap(),
        b"editor replacement\n"
    );
}

#[cfg(windows)]
#[test]
fn config_retained_writer_review_releases_source_for_editor_atomic_save() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"reviewed original\n").unwrap();
    let review = super::review(&path, false).unwrap();
    let original_identity = review.original.identity.clone();
    let mut editor = tempfile::NamedTempFile::new_in(fixture.path()).unwrap();
    editor.write_all(b"editor atomic save\n").unwrap();
    editor.as_file().sync_all().unwrap();
    editor.persist(&path).unwrap();
    assert_eq!(review.before(), "reviewed original\n");
    assert_eq!(fs::read(&path).unwrap(), b"editor atomic save\n");
    let current = fs::File::open(&path).unwrap();
    assert_ne!(
        super::platform::identity(&current).unwrap(),
        original_identity
    );
    assert_eq!(
        fs::read_dir(fixture.path().join(".airk/agent-edits/v1"))
            .unwrap()
            .count(),
        1,
        "review alone creates only the ownership marker, never a publication receipt"
    );
}

#[test]
fn config_retained_writer_never_recreates_a_late_user_deletion() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let result = io::with_before_publish(
        |path| fs::remove_file(path).unwrap(),
        || {
            io::edit_file_for(
                Operation::Repair,
                &path,
                Some(fixture.path()),
                false,
                |_| Ok("prepared\n".into()),
            )
        },
    );
    assert_eq!(result.unwrap_err().kind, EditFailureKind::Refused);
    assert!(!path.exists());
    let (_, receipt) = one_receipt(fixture.path());
    assert_eq!(receipt.state, State::RefusedRetained);
    assert_eq!(receipt.after.unwrap().target, Observation::Absent);
}

#[test]
fn config_retained_writer_noop_observer_preserves_exact_proposal_and_receipt() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let observed = count.clone();
    let result = io::with_before_publish(
        move |_| observed.set(observed.get() + 1),
        || {
            io::edit_file_for(
                Operation::Repair,
                &path,
                Some(fixture.path()),
                false,
                |_| Ok("prepared\n".into()),
            )
        },
    );
    assert!(result.unwrap().changed);
    assert_eq!(count.get(), 1);
    assert_eq!(fs::read(&path).unwrap(), b"prepared\n");
    assert_eq!(
        one_receipt(fixture.path()).1.state,
        State::PublishedRetained
    );
}

#[test]
fn config_retained_writer_unsupported_package_refuses_before_original_bytes_or_callback() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let parent = fixture.path();
    fs::write(parent.join("Cargo.toml"), "[package]\n").unwrap();
    let path = parent.join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let result = io::edit_file_for(Operation::Connect, &path, Some(parent), false, |_| {
        panic!("unqualified context must not reach the source-edit callback")
    });
    assert_eq!(
        result.unwrap_err().kind,
        EditFailureKind::RecoveryCopyUnavailable
    );
    assert_eq!(fs::read(&path).unwrap(), b"original\n");
    assert!(!parent.join(".airk").exists());
}

#[test]
fn config_retained_writer_receipt_failure_keeps_both_objects_and_blocks_replay_before_source_read()
{
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let result = with_final_record_failure(|| {
        io::edit_file_for(
            Operation::Connect,
            &path,
            Some(fixture.path()),
            false,
            |_| Ok("prepared\n".into()),
        )
    });
    assert_eq!(result.unwrap_err().kind, EditFailureKind::OutcomeUnknown);
    assert_eq!(fs::read(&path).unwrap(), b"prepared\n");
    let (directory, receipt) = one_receipt(fixture.path());
    assert_eq!(
        receipt.state,
        State::PublicationStarted,
        "the last synced record never claims final success"
    );
    assert_eq!(
        fs::read(retained_path(&directory, &receipt)).unwrap(),
        b"original\n"
    );
    // Invalid source UTF-8 distinguishes pending admission from a source read:
    // the root barrier must refuse before decoding this later user input.
    fs::write(&path, [0xff]).unwrap();
    let refused = io::edit_file_for(
        Operation::Connect,
        &path,
        Some(fixture.path()),
        false,
        |_| panic!("pending publication cannot reach another source-edit callback"),
    )
    .unwrap_err();
    assert_eq!(refused.kind, EditFailureKind::Refused);
    assert!(refused.to_string().contains("retained transaction"));
    assert_eq!(fs::read(&path).unwrap(), [0xff]);
    assert_eq!(one_receipt(fixture.path()).0, directory);
}

#[test]
fn config_retained_writer_preserves_open_writer_growth_and_refuses_new_admission_over_budget() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let original = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    assert!(
        io::edit_file_for(
            Operation::Repair,
            &path,
            Some(fixture.path()),
            false,
            |_| Ok("prepared\n".into())
        )
        .unwrap()
        .changed
    );
    let (directory, receipt) = one_receipt(fixture.path());
    let retained = retained_path(&directory, &receipt);
    assert_eq!(
        airk_process::directory::identity(&original).unwrap(),
        airk_process::directory::identity(&File::open(&retained).unwrap()).unwrap()
    );
    original.set_len(64 * 1024 * 1024 + 1).unwrap();
    original.sync_all().unwrap();
    let refused = io::edit_file_for(
        Operation::Repair,
        &path,
        Some(fixture.path()),
        false,
        |_| panic!("an enlarged retained object must stop admission before source reads"),
    )
    .unwrap_err();
    assert_eq!(refused.kind, EditFailureKind::RecoveryCopyUnavailable);
    let archive = fixture.path().join(".airk/agent-edits/v1");
    let native = archive.to_str().unwrap();
    let displayed = native.strip_prefix(r"\\?\").unwrap_or(native);
    assert!(
        refused
            .to_string()
            .contains(&format!("from {displayed} and leave owner.json."))
    );
    assert_eq!(
        fs::metadata(&retained).unwrap().len(),
        67_108_865,
        "never truncate or delete the open writer's actual object"
    );
    assert_eq!(fs::read(&path).unwrap(), b"prepared\n");
    assert_eq!(one_receipt(fixture.path()).0, directory);
}

#[test]
fn config_retained_writer_capacity_refuses_seventeenth_transaction_without_eviction() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, "initial\n").unwrap();
    let mut oldest = None;
    for version in 0..16 {
        let edit = io::edit_file_for(
            Operation::Repair,
            &path,
            Some(fixture.path()),
            false,
            |_| Ok(format!("version {version}\n")),
        )
        .unwrap();
        assert!(edit.changed);
        if oldest.is_none() {
            oldest = edit.recovery;
        }
    }
    let result = io::edit_file_for(
        Operation::Repair,
        &path,
        Some(fixture.path()),
        false,
        |_| panic!("capacity refusal must precede the next source-edit callback"),
    );
    let failure = result.unwrap_err();
    assert_eq!(failure.kind, EditFailureKind::RecoveryCopyUnavailable);
    let archive = fixture.path().join(".airk/agent-edits/v1");
    let message = failure.to_string();
    assert!(message.contains("at most 16 recovery copies"));
    let native = archive.to_str().unwrap();
    let displayed = native.strip_prefix(r"\\?\").unwrap_or(native);
    assert!(message.contains(&format!("from {displayed} and leave owner.json.")));
    let count = fs::read_dir(&archive)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .count();
    assert_eq!(count, 16);
    assert_eq!(fs::read_to_string(&path).unwrap(), "version 15\n");

    let oldest = oldest.unwrap();
    let transaction = oldest.parent().unwrap();
    assert_eq!(transaction.parent(), Some(archive.as_path()));
    fs::remove_dir_all(transaction).unwrap();
    let next = io::edit_file_for(
        Operation::Repair,
        &path,
        Some(fixture.path()),
        false,
        |_| Ok("after removing a finished transaction\n".into()),
    )
    .unwrap();
    assert_eq!(fs::read(next.recovery.unwrap()).unwrap(), b"version 15\n");
    assert!(archive.join("owner.json").is_file());
}

#[test]
fn config_retained_writer_removing_copy_below_capacity_keeps_edits_available() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    let path = root.join("mcp.json");
    fs::write(&path, "original").unwrap();
    let first = io::edit_file_for(Operation::Connect, &path, Some(root), false, |_| {
        Ok("first".into())
    })
    .unwrap();
    let copy = first.recovery.unwrap();
    let directory = copy.parent().unwrap();
    fs::remove_file(&copy).unwrap();
    assert!(directory.join("receipt.json").is_file());
    let second = io::edit_file_for(Operation::Repair, &path, Some(root), false, |_| {
        Ok("second".into())
    })
    .unwrap();
    assert_eq!(fs::read(second.recovery.unwrap()).unwrap(), b"first");
    assert_eq!(fs::read(&path).unwrap(), b"second");
}

#[test]
fn config_retained_writer_low_space_explains_independent_refusal() {
    let failure = require_recovery_space(0).unwrap_err();
    assert_eq!(failure.kind, EditFailureKind::RecoveryCopyUnavailable);
    assert!(failure.to_string().contains("not enough free disk space"));
}

#[cfg(windows)]
#[test]
fn config_retained_writer_refuses_unqualified_named_streams_without_archiving_source() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let stream = PathBuf::from(format!("{}:synthetic_fixture", path.display()));
    fs::write(&stream, b"independent stream\n").unwrap();
    let result = io::edit_file_for(
        Operation::Repair,
        &path,
        Some(fixture.path()),
        false,
        |_| panic!("named streams require manual editing before source capture"),
    );
    assert_eq!(result.unwrap_err().kind, EditFailureKind::Refused);
    assert_eq!(fs::read(&path).unwrap(), b"original\n");
    assert_eq!(fs::read(stream).unwrap(), b"independent stream\n");
    assert!(!fixture.path().join(".airk").exists());
}

#[test]
fn config_retained_writer_nested_project_file_uses_its_actual_parent_binding() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let parent = fixture.path().join(".vscode");
    airk_ipc::endpoint::prepare_root(&parent).unwrap();
    let path = parent.join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    assert!(
        io::edit_file_for(
            Operation::Connect,
            &path,
            Some(fixture.path()),
            false,
            |_| Ok("prepared\n".into())
        )
        .unwrap()
        .changed
    );
    let (directory, receipt) = one_receipt(&parent);
    assert_eq!(receipt.state, State::PublishedRetained);
    assert_eq!(
        receipt.parent,
        platform::identity(OpenedDirectory::open(&parent).unwrap().as_file()).unwrap()
    );
    assert_eq!(
        fs::read(retained_path(&directory, &receipt)).unwrap(),
        b"original\n"
    );
}

#[test]
fn config_retained_writer_never_adopts_or_rewrites_unknown_root_markers() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let path = fixture.path().join("mcp.json");
    fs::write(&path, b"original\n").unwrap();
    let marker = fixture.path().join(".airk/agent-edits/v1/owner.json");
    for relative in [".airk", ".airk/agent-edits", ".airk/agent-edits/v1"] {
        airk_ipc::endpoint::prepare_root(&fixture.path().join(relative)).unwrap();
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&marker)
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .unwrap();
    }
    file.write_all(br#"{"schema":"airk.agent-config-edit-root/99"}"#)
        .unwrap();
    file.sync_all().unwrap();
    drop(file);
    let result = io::edit_file_for(
        Operation::Remove,
        &path,
        Some(fixture.path()),
        false,
        |_| panic!("unknown marker must refuse before source decoding/editing"),
    );
    assert_eq!(result.unwrap_err().kind, EditFailureKind::Refused);
    assert_eq!(fs::read(&path).unwrap(), b"original\n");
    assert_eq!(
        fs::read(marker).unwrap(),
        br#"{"schema":"airk.agent-config-edit-root/99"}"#
    );
}

#[test]
fn config_retained_writer_unmarked_git_keeps_recovery_out_of_real_index() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    fs::remove_file(root.join("package.json")).unwrap();
    fs::write(
        root.join(".gitignore"),
        ".airk/*\n!.airk/agent-edits/\n!.airk/agent-edits/**\n",
    )
    .unwrap();
    let path = root.join("mcp.json");
    let original = br#"{"fixture":"synthetic-secret-before-connect"}"#;
    fs::write(&path, original).unwrap();
    let edit = io::edit_file_for(Operation::Connect, &path, Some(root), false, |_| {
        Ok("{}".into())
    })
    .unwrap();
    assert!(edit.changed);
    let recovery = edit.recovery.unwrap();
    assert!(recovery.is_absolute());
    assert_eq!(fs::read(&recovery).unwrap(), original);
    assert_eq!(
        fs::read(root.join(".airk/agent-edits/.gitignore")).unwrap(),
        b"*\n"
    );
    assert_eq!(fs::read(&path).unwrap(), b"{}");

    fixture.git(&["add", "-A"]);
    let index = std::process::Command::new(super::super::eligibility::git_program(root).unwrap())
        .args(["ls-files", "-z", "--cached"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(index.status.success());
    assert_eq!(
        index.stdout,
        b".gitignore\0empty-excludes\0mcp.json\0payload/main.js\0"
    );
}

#[test]
fn config_retained_writer_adopts_ignore_only_in_valid_legacy_archive() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    let path = root.join("mcp.json");
    fs::write(&path, "original").unwrap();
    let first = io::edit_file_for(Operation::Connect, &path, Some(root), false, |_| {
        Ok("next".into())
    })
    .unwrap();
    let (transaction, _) = one_receipt(root);
    let receipt = transaction.join("receipt.json");
    let marker = root.join(".airk/agent-edits/v1/owner.json");
    let ignore = root.join(".airk/agent-edits/.gitignore");
    let receipt_before = fs::read(&receipt).unwrap();
    let marker_before = fs::read(&marker).unwrap();
    fs::remove_file(&ignore).unwrap();
    let second = io::edit_file_for(Operation::Repair, &path, Some(root), false, |_| {
        Ok("after".into())
    })
    .unwrap();
    assert_eq!(fs::read(ignore).unwrap(), b"*\n");
    assert_eq!(fs::read(marker).unwrap(), marker_before);
    assert_eq!(fs::read(receipt).unwrap(), receipt_before);
    assert_eq!(fs::read(first.recovery.unwrap()).unwrap(), b"original");
    assert_eq!(fs::read(second.recovery.unwrap()).unwrap(), b"next");
}

#[test]
fn config_retained_writer_refuses_pretracked_and_changed_ignore_without_touching_settings() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    let path = root.join("mcp.json");
    fs::write(&path, "original").unwrap();
    let edit = || {
        io::edit_file_for(Operation::Remove, &path, Some(root), false, |_| {
            Ok("edited".into())
        })
    };
    edit().unwrap();
    let ignore = root.join(".airk/agent-edits/.gitignore");
    let tracked = ".airk/agent-edits/v1/owner.json";
    fixture.git(&["add", "--force", "--", tracked]);
    fs::remove_file(&ignore).unwrap();
    let failure = edit().unwrap_err();
    assert!(failure.to_string().contains("already tracks"));
    assert!(!ignore.exists());
    assert_eq!(fs::read(&path).unwrap(), b"edited");
    fixture.git(&["rm", "--cached", "--", tracked]);
    assert!(!edit().unwrap().changed);
    fs::write(&ignore, "!*\n").unwrap();
    let failure = edit().unwrap_err();
    assert!(failure.to_string().contains("expected wildcard"));
    assert_eq!(fs::read(&ignore).unwrap(), b"!*\n");
    assert_eq!(fs::read(&path).unwrap(), b"edited");
}

#[test]
fn config_retained_writer_rechecks_archive_at_staging_and_publication() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    for before_publish in [false, true] {
        let fixture = Editable::new();
        let root = fixture.path();
        let path = root.join("mcp.json");
        fs::write(&path, "original").unwrap();
        let ignore = root.join(".airk/agent-edits/.gitignore");
        let edit = || {
            io::edit_file_for(Operation::Repair, &path, Some(root), false, |_| {
                if !before_publish {
                    fs::write(&ignore, "!*\n").unwrap();
                }
                Ok("edited".into())
            })
        };
        let outcome = if before_publish {
            let ignore_at_publish = ignore.clone();
            io::with_before_publish(move |_| fs::write(ignore_at_publish, "!*\n").unwrap(), edit)
        } else {
            edit()
        };
        let failure = outcome.unwrap_err();
        assert_eq!(failure.kind, EditFailureKind::Refused);
        assert!(
            failure.to_string().contains("expected wildcard"),
            "{failure}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"original");
        if before_publish {
            assert_eq!(one_receipt(root).1.state, State::Prepared);
        } else {
            assert_eq!(
                fs::read_dir(root.join(".airk/agent-edits/v1"))
                    .unwrap()
                    .count(),
                1
            );
        }
    }
}

#[test]
fn config_retained_writer_new_and_unchanged_edits_have_no_recovery() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    let path = root.join("mcp.json");
    let edit = || {
        io::edit_file_for(Operation::Connect, &path, Some(root), true, |_| {
            Ok("content".into())
        })
    };
    let created = edit().unwrap();
    assert!(created.changed);
    assert!(created.recovery.is_none());
    let unchanged = edit().unwrap();
    assert!(!unchanged.changed);
    assert!(unchanged.recovery.is_none());
}

#[test]
fn config_retained_writer_git_environment_allows_only_observation_safe_variables() {
    const FIXTURE: &str = "AIRK_TEST_CONFIG_EDIT_GIT_ENV_FILE";
    const REFUSAL: &str = "AIRK_TEST_CONFIG_EDIT_GIT_ENV_REFUSAL";
    const VALUE: &str = "private-fixture-variable-value";
    if let Some(path) = std::env::var_os(FIXTURE) {
        let path = PathBuf::from(path);
        let outcome = io::edit_file_for(Operation::Connect, &path, path.parent(), false, |_| {
            Ok("updated settings".into())
        });
        if let Ok(name) = std::env::var(REFUSAL) {
            let failure = outcome.unwrap_err();
            assert_eq!(failure.kind, EditFailureKind::RecoveryCopyUnavailable);
            let message = failure.to_string();
            assert!(message.contains(&name), "{message}");
            assert!(!message.contains(VALUE));
            assert_eq!(fs::read(path).unwrap(), b"earlier settings");
        } else {
            let edit = outcome.unwrap();
            assert!(edit.changed);
            assert_eq!(
                fs::read(edit.recovery.unwrap()).unwrap(),
                b"earlier settings"
            );
            assert_eq!(fs::read(path).unwrap(), b"updated settings");
        }
        return;
    }
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let mut cases = vec![
        (vec!["GIT_EDITOR", "GIT_ASKPASS"], None),
        (vec!["GIT_DIR"], Some("GIT_DIR")),
        (vec!["GIT_INDEX_FILE"], Some("GIT_INDEX_FILE")),
        (vec!["GIT_CONFIG_COUNT"], Some("GIT_CONFIG_COUNT")),
        (vec!["GIT_UNKNOWN_FIXTURE"], Some("GIT_UNKNOWN_FIXTURE")),
    ];
    if cfg!(windows) {
        cases.push((vec!["git_editor"], None));
        cases.push((vec!["git_dir"], Some("git_dir")));
    }
    for (variables, refusal) in cases {
        let fixture = Editable::new();
        let path = fixture.path().join("mcp.json");
        fs::write(&path, b"earlier settings").unwrap();
        let thread = std::thread::current();
        let name = thread.name().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", name, "--nocapture"])
            .env(FIXTURE, &path);
        for variable in variables {
            child.env(variable, VALUE);
        }
        if let Some(name) = refusal {
            child.env(REFUSAL, name);
        }
        let result = child.output().unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success()
                && stdout
                    .lines()
                    .any(|line| line.starts_with("test result: ok. 1 passed;")),
            "{stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        if refusal.is_some() {
            assert!(!fixture.path().join(".airk").exists());
        }
    }
}

#[test]
fn recovery_path_display_handles_drive_and_unc_prefixes() {
    for (original, expected) in [
        (
            r"\\?\C:\private\.airk\agent-edits\v1\a1\before",
            r"C:\private\.airk\agent-edits\v1\a1\before",
        ),
        (
            r"\\?\UNC\server\share\.airk\agent-edits\v1\a1",
            r"\\server\share\.airk\agent-edits\v1\a1",
        ),
        (r"\\?\unc\server\share\v1", r"\\server\share\v1"),
        (r"C:\private\before", r"C:\private\before"),
        ("/private/before", "/private/before"),
        (r"\\?\C:relative", r"\\?\C:relative"),
        (r"\\?\UNC\server", r"\\?\UNC\server"),
        (r"\\?\Volume{abc}\before", r"\\?\Volume{abc}\before"),
        (r"\\?\C:\private.\before", r"\\?\C:\private.\before"),
        (
            r"\\?\UNC\server\share\private \before",
            r"\\?\UNC\server\share\private \before",
        ),
        (r"\\?\C:\private\..\before", r"\\?\C:\private\..\before"),
        (r"\\?\C:\private\NUL.txt", r"\\?\C:\private\NUL.txt"),
        (r"\\?\C:\private\LPT¹.txt", r"\\?\C:\private\LPT¹.txt"),
    ] {
        assert_eq!(
            display_recovery_path(Path::new(original)).to_str(),
            Some(expected),
            "{original}"
        );
    }
    let within_limit = format!(r"C:\{}\before", "x".repeat(249));
    let verbatim = format!(r"\\?\{within_limit}");
    assert_eq!(
        display_recovery_path(Path::new(&verbatim)),
        Path::new(&within_limit)
    );
    let over_limit = format!(r"\\?\UNC\server\share\{}\before", "x".repeat(250));
    assert_eq!(
        display_recovery_path(Path::new(&over_limit)),
        Path::new(&over_limit)
    );
}

#[cfg(windows)]
thread_local! {
    static DAMAGE_BACKUP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static INTERRUPT_SHARED_WRITE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FORCE_SHARED_PROJECT_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(windows)]
pub(super) fn observe_locked_backup(path: &Path, backup: &File) {
    if DAMAGE_BACKUP.with(|flag| flag.replace(false)) {
        // The source must already be exclusively open, even before mutation.
        let error = fs::OpenOptions::new().write(true).open(path).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(32));
        backup.set_len(0).unwrap();
    }
}

#[cfg(windows)]
#[test]
fn config_shared_windows_backup_verification_precedes_any_live_write() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    let path = root.join(".mcp.json");
    fs::write(&path, "original").unwrap();
    DAMAGE_BACKUP.with(|flag| flag.set(true));
    let run = || {
        with_shared_project_mode(|| {
            io::edit_file_for(Operation::Connect, &path, Some(root), false, |_| {
                Ok("new".into())
            })
        })
    };
    let error = run().unwrap_err();
    assert_eq!(error.kind, EditFailureKind::RecoveryCopyUnavailable);
    assert!(
        error.to_string().contains("verify the private backup"),
        "{error}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"original");
    assert!(run().unwrap_err().to_string().contains("Do not replay"));
    assert_eq!(fs::read(&path).unwrap(), b"original");
}

#[cfg(windows)]
pub(super) fn interrupt_shared_write() -> bool {
    INTERRUPT_SHARED_WRITE.with(|flag| flag.replace(false))
}

#[cfg(windows)]
pub(super) fn force_shared_project_mode() -> bool {
    FORCE_SHARED_PROJECT_MODE.with(std::cell::Cell::get)
}

#[cfg(windows)]
fn with_shared_project_mode<T>(run: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FORCE_SHARED_PROJECT_MODE.with(|force| force.set(false));
        }
    }
    FORCE_SHARED_PROJECT_MODE.with(|force| assert!(!force.replace(true)));
    let _reset = Reset;
    run()
}

#[cfg(windows)]
#[test]
fn config_shared_windows_edits_locked_object_and_keeps_private_copy_out_of_git() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    fs::remove_file(root.join("package.json")).unwrap();
    fs::create_dir(root.join(".airk")).unwrap();
    fs::write(root.join(".airk/keep"), b"unrelated AIRK state").unwrap();
    fs::write(
        root.join(".gitignore"),
        ".airk/*\n!.airk/agent-edits/\n!.airk/agent-edits/**\n",
    )
    .unwrap();
    let path = root.join(".mcp.json");
    let original = br#"{"mcpServers":{"own":{"command":"fixture"}},"unknown":"original value"}"#;
    let next = r#"{"mcpServers":{"own":{"command":"fixture"}}}"#;
    fs::write(&path, original).unwrap();
    let identity = platform::identity(&File::open(&path).unwrap()).unwrap();
    let recovery = with_shared_project_mode(|| {
        assert!(force_shared_project_mode());
        io::edit_file_for(Operation::Connect, &path, Some(root), false, |seen| {
            assert_eq!(seen.unwrap().as_bytes(), original);
            Ok(next.into())
        })
    })
    .unwrap()
    .recovery
    .unwrap();
    assert_eq!(
        platform::identity(&File::open(&path).unwrap()).unwrap(),
        identity,
        "a shared project edit must keep the live file identity"
    );
    let copy = File::open(&recovery).unwrap();
    airk_ipc::endpoint::require_private_metadata_handle(&copy).unwrap();
    assert_ne!(platform::identity(&copy).unwrap(), identity);
    assert_eq!(fs::read(&recovery).unwrap(), original);
    assert_eq!(fs::read(&path).unwrap(), next.as_bytes());
    assert_eq!(
        fs::read(root.join(".airk/keep")).unwrap(),
        b"unrelated AIRK state"
    );
    drop(copy);

    fixture.git(&["add", "-A"]);
    let index = std::process::Command::new(super::super::eligibility::git_program(root).unwrap())
        .args(["ls-files", "-z", "--cached"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(index.status.success());
    assert_eq!(
        index.stdout,
        b".gitignore\0.mcp.json\0empty-excludes\0payload/main.js\0"
    );
}

#[cfg(windows)]
#[test]
fn config_shared_windows_refuses_busy_and_stale_targets() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    let path = root.join(".mcp.json");
    fs::write(&path, b"original").unwrap();
    let run = || {
        with_shared_project_mode(|| {
            io::edit_file_for(Operation::Repair, &path, Some(root), false, |_| {
                Ok("edit".into())
            })
        })
    };
    let open = File::open(&path).unwrap();
    let busy = run().unwrap_err();
    assert_eq!(busy.kind, EditFailureKind::Refused);
    assert!(busy.to_string().contains("exclusive"), "{busy}");
    drop(open);
    let concurrent = path.clone();
    let stale = io::with_before_publish(
        move |_| fs::write(concurrent, b"concurrent bytes").unwrap(),
        run,
    )
    .unwrap_err();
    assert_eq!(stale.kind, EditFailureKind::Refused);
    assert!(stale.to_string().contains("changed"));
    assert_eq!(fs::read(&path).unwrap(), b"concurrent bytes");
    assert_eq!(
        fs::read_dir(root.join(".airk/agent-edits/v1"))
            .unwrap()
            .count(),
        1
    );
}

#[cfg(windows)]
#[test]
fn config_shared_windows_refuses_linked_source_before_callback() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    let path = root.join(".mcp.json");
    let alias = root.join("alias");
    fs::write(&path, b"original").unwrap();
    fs::hard_link(&path, &alias).unwrap();
    let error = with_shared_project_mode(|| {
        io::edit_file_for(Operation::Repair, &path, Some(root), false, |_| {
            panic!("linked source must refuse before reading the proposal")
        })
    })
    .unwrap_err();
    assert!(error.to_string().contains("link"), "{error}");
    assert_eq!(fs::read(&alias).unwrap(), b"original");
    assert!(!root.join(".airk").exists());
}

#[cfg(windows)]
#[test]
fn config_shared_windows_connect_preserves_all_three_project_formats() {
    use super::super::{Agent, Scope, connect_scoped};
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    fs::remove_file(root.join("package.json")).unwrap();
    let url = "http://127.0.0.1:62133/mcp";
    for (agent, relative, original, untouched) in [
        (
            Agent::Claude,
            ".mcp.json",
            r#"{"mcpServers":{"local":{"command":"keep"}},"other":42}"#,
            r#""local":{"command":"keep"}"#,
        ),
        (
            Agent::Codex,
            ".codex/config.toml",
            "# keep this\n[mcp_servers.local]\ncommand = \"keep\"\n",
            "command = \"keep\"",
        ),
        (
            Agent::Copilot,
            ".vscode/mcp.json",
            r#"{"servers":{"local":{"command":"keep"}},"other":42}"#,
            r#""local":{"command":"keep"}"#,
        ),
    ] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, original).unwrap();
        let attributes = || {
            let file = File::open(&path).unwrap();
            (
                platform::identity(&file).unwrap(),
                project_windows::source_security(&file).unwrap(),
            )
        };
        let initial = attributes();
        let connect = || {
            with_shared_project_mode(|| {
                io::preflight_edit(&path, false)?;
                io::edit_file_for(Operation::Connect, &path, Some(root), true, |source| {
                    connect_scoped(agent, Scope::Project, source, "airk", url, None)
                })
            })
        };
        let copy = connect().unwrap().recovery.unwrap();
        assert_eq!(attributes(), initial);
        assert_eq!(fs::read_to_string(&copy).unwrap(), original);
        let current = fs::read_to_string(&path).unwrap();
        for field in [
            url,
            untouched,
            if agent == Agent::Codex {
                "# keep this"
            } else {
                r#""other":42"#
            },
        ] {
            assert!(current.contains(field), "{agent:?} missing {field}");
        }
        let receipt: serde_json::Value =
            serde_json::from_slice(&fs::read(copy.with_file_name("receipt.json")).unwrap())
                .unwrap();
        assert_eq!(receipt["schema"], "airk.agent-config-locked-copy/1");
        assert_eq!(receipt["complete"], true);
        assert_eq!(receipt["operation"], "connect");
        assert_eq!(
            receipt["target_basename"],
            path.file_name().unwrap().to_str().unwrap()
        );
        assert!(!connect().unwrap().changed);
        fs::write(&copy, "damaged backup").unwrap();
        let refused = connect().unwrap_err();
        assert!(refused.to_string().contains("Do not replay"), "{refused}");
        assert_eq!(fs::read_to_string(&path).unwrap(), current);
    }
}

#[cfg(windows)]
#[test]
fn config_shared_windows_interruption_requires_manual_recovery_and_blocks_replay() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    for partial in [true, false] {
        let fixture = Editable::new();
        let root = fixture.path();
        let path = root.join(".mcp.json");
        fs::write(&path, "original").unwrap();
        let run = || {
            with_shared_project_mode(|| {
                io::edit_file_for(Operation::Connect, &path, Some(root), false, |_| {
                    Ok("new".into())
                })
            })
        };
        let error = if partial {
            INTERRUPT_SHARED_WRITE.with(|flag| flag.set(true));
            run()
        } else {
            with_final_record_failure(run)
        }
        .unwrap_err();
        assert_eq!(error.kind, EditFailureKind::OutcomeUnknown);
        let directory = fs::read_dir(root.join(".airk/agent-edits/v1"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|p| p.is_dir())
            .unwrap();
        let copy = directory.join("before");
        let shown = display_recovery_path(&copy).display().to_string();
        assert!(error.to_string().contains(&shown), "{error}");
        assert_eq!(fs::read(&copy).unwrap(), b"original");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            if partial { "neiginal" } else { "new" }
        );
        let retry = run().unwrap_err();
        assert!(retry.to_string().contains(&shown), "{retry}");
        assert_eq!(fs::read(&copy).unwrap(), b"original");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            if partial { "neiginal" } else { "new" }
        );
    }
}

#[cfg(windows)]
#[test]
fn config_shared_windows_refuses_same_bytes_replacement_and_late_alias() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    for link in [false, true] {
        let fixture = Editable::new();
        let root = fixture.path();
        let path = root.join(".mcp.json");
        fs::write(&path, "original").unwrap();
        let error = io::with_before_publish(
            move |current| {
                let alias = current.with_file_name("kept");
                if link {
                    fs::hard_link(current, alias).unwrap();
                } else {
                    fs::rename(current, alias).unwrap();
                    fs::write(current, "original").unwrap();
                }
            },
            || {
                with_shared_project_mode(|| {
                    io::edit_file_for(Operation::Connect, &path, Some(root), false, |_| {
                        Ok("proposal".into())
                    })
                })
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, EditFailureKind::Refused);
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read(root.join("kept")).unwrap(), b"original");
    }
}

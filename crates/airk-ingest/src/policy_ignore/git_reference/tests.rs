// SPDX-License-Identifier: Apache-2.0
use super::*;

fn base() -> &'static Path {
    if cfg!(windows) {
        Path::new(r"C:\fixtures\source")
    } else {
        Path::new("/fixtures/source")
    }
}

#[test]
fn rejects_remote_and_device_locators_before_any_io() {
    let forbidden = [
        "//example.invalid/fixture",
        r"\\example.invalid\fixture",
        r"\\?\UNC\example.invalid\fixture",
        r"\\.\C:\fixture",
    ];
    for written in forbidden {
        assert_eq!(
            resolve(base(), written)
                .unwrap_err()
                .downcast_ref::<GitReferenceFailure>(),
            Some(&Unsupported),
        );
    }
    #[cfg(windows)]
    for written in [
        r"C:fixture",
        r"\fixture",
        "//?/UNC/example.invalid/fixture",
        "./CON",
        "./data:file",
    ] {
        assert_eq!(
            resolve(base(), written)
                .unwrap_err()
                .downcast_ref::<GitReferenceFailure>(),
            Some(&Unsupported),
        );
    }
}

#[test]
fn relative_ascents_can_only_precede_descents() -> Result<()> {
    assert_eq!(
        resolve(base(), "../control")?,
        base().with_file_name("control")
    );
    assert!(resolve(base(), "./sub/../control").is_err());
    Ok(())
}

#[test]
fn unexpanded_names_do_not_implicitly_use_the_environment() -> Result<()> {
    assert_eq!(resolve(base(), "%GIT_DIR%")?, base().join("%GIT_DIR%"));
    Ok(())
}

#[test]
fn public_reasons_exclude_the_original_retry_details() {
    use crate::control_snapshot::{ControlDrift, ControlDriftKind};
    let drift = ControlDrift {
        kind: ControlDriftKind::Inputs,
    };
    let error = capture_failure(anyhow::Error::new(drift).context("fixture private locator"));
    assert_eq!(
        error.downcast_ref::<GitReferenceFailure>(),
        Some(&GitReferenceFailure::Unreadable)
    );
    assert_eq!(error.downcast_ref::<ControlDrift>(), Some(&drift));
    assert_eq!(
        error.to_string(),
        "AIRK could not read the Git files of this folder. Another program may be using them. Try again shortly."
    );
    assert!(format!("{error:#}").contains("fixture private locator"));
    let expected = [
        (
            Broken,
            "AIRK could not check the Git link of this worktree or submodule, so it did not index the folder. Run git status there to see if the link is broken.",
        ),
        (
            Unsupported,
            "AIRK cannot use exclusions with this Git folder layout yet, so it did not index the folder. Remove the exclusions of this folder to index it.",
        ),
        (
            NameEquivalence,
            "AIRK cannot use exclusions with this Git folder yet, because the names of its folders contain letters that AIRK cannot compare safely. AIRK did not index the folder.",
        ),
    ];
    for (failure, public) in expected {
        assert_eq!(
            anyhow::Error::msg("private fixture locator")
                .context(failure)
                .to_string(),
            public
        );
    }
}

#[test]
fn failing_git_control_canonicalization_keeps_locators_out_of_the_error_chain() -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let path = fixture.path().join("private-fixture-git-control-locator");
    for error in [
        canonical_control_file(&path).expect_err("missing file canonicalized"),
        canonical_control_directory(&path).expect_err("missing directory canonicalized"),
    ] {
        let text = format!("{error:#}");
        assert!(
            !text.contains("private-fixture-git-control-locator"),
            "{text}"
        );
        assert!(error.downcast_ref::<std::io::Error>().is_some());
    }
    Ok(())
}

#[cfg(any(windows, unix))]
#[test]
fn git_control_preflight_refuses_redirected_ancestors() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let physical = root.join("metadata");
    std::fs::create_dir(&physical)?;
    std::fs::write(physical.join("exclude"), "fixture.md\n")?;
    let alias = root.join("alias");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&physical, &alias)?;
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(local_path(&alias)?)
            .arg(local_path(&physical)?)
            .output()?;
        ensure!(status.status.success(), "fixture junction was not created");
    }
    qualify(&physical.join("exclude"), false)?;
    let error = qualify(&alias.join("exclude"), false).unwrap_err();
    assert_eq!(
        error.downcast_ref::<GitReferenceFailure>(),
        Some(&Unsupported)
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn only_local_drive_types_may_be_opened() -> Result<()> {
    for drive in [2, 3, 5, 6] {
        local_drive(drive)?;
    }
    for (drive, failure) in [
        (0, GitReferenceFailure::Unreadable),
        (1, Broken),
        (4, Unsupported),
    ] {
        assert_eq!(
            local_drive(drive).unwrap_err().downcast_ref(),
            Some(&failure)
        );
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn native_ancestor_errors_distinguish_a_link_from_temporary_io() {
    assert_eq!(ancestor_open_failure(libc::ELOOP), Unsupported);
    assert_eq!(ancestor_open_failure(libc::ENOTDIR), Unsupported);
    assert_eq!(ancestor_open_failure(libc::ENOENT), Broken);
    assert_eq!(
        ancestor_open_failure(libc::EACCES),
        GitReferenceFailure::Unreadable
    );
}

#[test]
fn a_marker_cannot_designate_its_own_checkout_as_git_metadata() -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path().canonicalize()?;
    let mut matcher = ProtectedIgnore::local_with_controls(&root, None, &Default::default(), None)?;
    let marker = root.join(".git");
    std::fs::write(&marker, "gitdir: .\n")?;
    std::fs::write(root.join("HEAD"), "ref: refs/heads/main\n")?;
    std::fs::create_dir(root.join("info"))?;
    std::fs::write(root.join("info/exclude"), "ignored.md\n")?;

    let refusal = excludes(&mut matcher, &root, &marker, false)
        .expect_err("the marker cannot designate its checkout as metadata");
    assert_eq!(
        refusal.downcast_ref::<GitReferenceFailure>(),
        Some(&Unsupported)
    );
    Ok(())
}

#[test]
fn conflicting_or_indirect_submodule_backlinks_are_unsupported() {
    for config in [
        "[core]\nworktree = ../../source\n[core] # duplicate with ]\nworktree = ../../other\n",
        "[core]\nworktree = ../../source\n[include]\npath = config.local\n",
        "[core]\nworktree = ../../source\nworktree\n",
    ] {
        assert!(core_worktree(config).is_err());
    }
}

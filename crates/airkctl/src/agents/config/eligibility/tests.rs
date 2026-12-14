// SPDX-License-Identifier: Apache-2.0
use super::super::writer_test_support::Editable;
use super::*;
use serde_json::json;

#[test]
fn config_retained_eligibility_actual_git_and_literal_package_controls() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    Eligibility::review(fixture.path(), false).unwrap();
    assert!(
        !fixture.path().join(".airk").exists(),
        "admission creates no archive or receipt"
    );
    fs::write(fixture.path().join(".gitignore"), b"").unwrap();
    assert!(
        Eligibility::review(fixture.path(), false)
            .unwrap()
            .revalidate()
            .is_err()
    );
}

#[test]
fn config_retained_eligibility_git_failure_explains_how_to_check_the_folder() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let program = scratch.path().join("missing-git");
    let failure = git(
        &program,
        scratch.path(),
        &["check-ignore", "--", ".airk"],
        None,
    )
    .err()
    .expect("the absent Git executable cannot run");
    assert_eq!(
        failure,
        "AIRK could not finish checking this folder with Git. Run git status in the folder, then try again."
    );
}

#[test]
fn config_retained_eligibility_tracked_but_ignored_archive_is_refused() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let retained = fixture.path().join(".airk/agent-edits/placeholder");
    fs::create_dir_all(retained.parent().unwrap()).unwrap();
    fs::write(&retained, b"synthetic tracked fixture").unwrap();
    fixture.git(&["add", "--force", "--", ".airk/agent-edits/placeholder"]);
    assert!(
        Eligibility::review(fixture.path(), false).is_err(),
        "ignore does not protect already tracked files"
    );
}

#[test]
fn config_retained_eligibility_rechecks_changed_ignore_and_package_controls() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let admitted = Eligibility::review(fixture.path(), false).unwrap();
    fs::write(fixture.path().join(".gitignore"), b"").unwrap();
    assert!(admitted.revalidate().is_err());
    fs::write(fixture.path().join(".gitignore"), b".airk/\n").unwrap();
    fs::write(
        fixture.path().join("package.json"),
        br#"{"name":"changed","packageManager":"npm@11.12.1","files":["payload"]}"#,
    )
    .unwrap();
    assert!(
        admitted.revalidate().is_err(),
        "changed even if still disjoint requires fresh admission"
    );
}

#[test]
fn config_retained_eligibility_independent_package_overlap_and_automatic_entries() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let root = fixture.path();
    let archive = root.join(".airk/agent-edits");
    for mut value in [
        json!({"files":["payload"]}),
        json!({"files":[],"main":"index.js"}),
        json!({"files":["payload"],"bin":{"fixture":"payload/main.js"}}),
    ] {
        value["packageManager"] = json!("npm@11.12.1");
        npm_excludes(root, &archive, &serde_json::to_vec(&value).unwrap()).unwrap();
    }
    for mut value in [
        json!({}),
        json!({"files":["*"]}),
        json!({"files":["."]}),
        json!({"files":[".airk"]}),
        json!({"files":[".airk/agent-edits/v1"]}),
        json!({"files":["payload"],"main":".airk/agent-edits/v1/prepared"}),
        json!({"files":["payload"],"bin":{"fixture":".airk/agent-edits/v1/before"}}),
        json!({"files":["payload"],"directories":{"bin":".airk"}}),
        json!({"files":["payload"],"browser":".airk/agent-edits/v1/prepared"}),
        json!({"files":["payload"],"browser":{"server.js":"client.js"}}),
        json!({"files":["payload"],"bundleDependencies":[]}),
        json!({"files":["payload"],"workspaces":[]}),
        json!({"files":["payload"],"scripts":{"prepare":"copy private data"}}),
    ] {
        value["packageManager"] = json!("npm@11.12.1");
        assert!(
            npm_excludes(root, &archive, &serde_json::to_vec(&value).unwrap()).is_err(),
            "{value}"
        );
    }
    for version in [Value::Null, json!("npm@11.12.2"), json!("pnpm@11.12.1")] {
        let value = json!({"files":["payload"],"packageManager":version});
        assert!(npm_excludes(root, &archive, &serde_json::to_vec(&value).unwrap()).is_err());
    }
}

#[test]
fn config_retained_eligibility_unknown_packaging_context_refuses_without_source_reads() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    fs::write(
        fixture.path().join("Cargo.toml"),
        b"[package]\nname='fixture'\nversion='0.0.0'\n",
    )
    .unwrap();
    assert!(Eligibility::review(fixture.path(), false).is_err());
    assert!(!fixture.path().join(".airk").exists());
}

#[test]
fn config_retained_eligibility_never_executes_git_from_the_source_worktree() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    let actual = git_program(fixture.path()).unwrap();
    let shadow = fixture.path().join("shadow");
    fs::create_dir(&shadow).unwrap();
    fs::write(
        shadow.join(if cfg!(windows) { "git.exe" } else { "git" }),
        b"untrusted fixture; never execute",
    )
    .unwrap();
    let resolved = resolve_git_path(
        fixture.path(),
        vec![shadow, actual.parent().unwrap().into()].into_iter(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(resolved, actual);
}

#[test]
fn config_retained_eligibility_outside_git_checks_ancestors_without_executing_absent_git() {
    let scratch = airk_ipc::test_support::PrivateTempDir::new().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    let location = root.join("profile/moved");
    fs::create_dir_all(&location).unwrap();
    let no_git = |_: &Path| Ok(None);
    let ancestors = || location.ancestors().take(3);
    for user_level in [false, true] {
        assert!(matches!(
            source_with_git(&location, ancestors(), user_level, no_git).unwrap(),
            Source::OutsideGit { git: None }
        ));
    }

    for name in [
        "Cargo.toml",
        "pyproject.toml",
        "pom.xml",
        "build.gradle",
        "package.json",
    ] {
        fs::write(root.join(name), "{}").unwrap();
        let error = source_with_git(&location, ancestors(), false, no_git)
            .err()
            .unwrap();
        assert!(error.contains("Package marker"));
        assert!(error.contains(name));
        assert!(matches!(
            source_with_git(&location, ancestors(), true, no_git).unwrap(),
            Source::OutsideGit { git: None }
        ));
        fs::remove_file(root.join(name)).unwrap();
    }

    fs::write(root.join(".git"), "gitdir: /unavailable-fixture").unwrap();
    assert!(
        source_with_git(&location, ancestors(), false, no_git)
            .err()
            .unwrap()
            .contains("A Git marker was found")
    );
    fs::remove_file(root.join(".git")).unwrap();

    fs::write(root.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::create_dir(root.join("objects")).unwrap();
    assert!(
        source_with_git(&location, ancestors(), true, |_| panic!(
            "ambiguous bare repository must refuse before Git discovery"
        ))
        .err()
        .unwrap()
        .contains("bare or ambiguous Git repository")
    );
}

#[cfg(unix)]
#[test]
fn config_retained_eligibility_does_not_follow_redirected_markers() {
    use std::os::unix::fs::symlink;
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    symlink(root.join("unavailable"), root.join(".git")).unwrap();
    assert!(
        source_with_git(&root, root.ancestors(), true, |_| panic!(
            "redirected marker must refuse before Git discovery"
        ))
        .err()
        .unwrap()
        .contains("redirected or ambiguous")
    );
}

#[test]
fn config_retained_eligibility_git_without_package_checks_container_files() {
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let fixture = Editable::new();
    fs::remove_file(fixture.path().join("package.json")).unwrap();
    let parent = fixture.path().join("nested");
    fs::create_dir(&parent).unwrap();
    assert!(Eligibility::review(&parent, false).is_ok());
    for name in [
        "Cargo.toml",
        "pyproject.toml",
        "pom.xml",
        "build.gradle",
        "pnpm-lock.yaml",
    ] {
        let package = parent.join(name);
        fs::write(&package, "# synthetic fixture").unwrap();
        let error = Eligibility::review(&parent, false).err().unwrap();
        assert!(error.contains("Package marker"), "{error}");
        assert!(error.contains(name), "{error}");
        fs::remove_file(package).unwrap();
    }
    for name in [
        "Dockerfile",
        "Dockerfile.dev",
        "production.Dockerfile",
        "Containerfile",
        "Containerfile.dev",
        "compose.yml",
        "compose.yaml",
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.override.yml",
        "compose.override.yaml",
        "docker-compose.override.yml",
        "docker-compose.override.yaml",
        "DoCkErFiLe.TEST",
    ] {
        for directory in [fixture.path(), &parent] {
            let marker = directory.join(name);
            fs::write(&marker, "# synthetic fixture").unwrap();
            let error = Eligibility::review(&parent, false).err().unwrap();
            assert!(error.contains("Container build file"), "{error}");
            assert!(error.contains(name), "{error}");
            fs::remove_file(marker).unwrap();
        }
    }
    assert!(!fixture.path().join(".airk").exists());
}

#[cfg(unix)]
#[test]
fn config_retained_eligibility_outside_git_requires_installed_git_agreement() {
    use std::os::unix::fs::PermissionsExt;
    if !airk_ipc::test_support::enter_isolated_git_test() {
        return;
    }
    let scratch = airk_ipc::test_support::PrivateTempDir::new().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    let git = root.join("test-git");
    let observe = |script: &str| {
        fs::write(&git, script).unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o700)).unwrap();
        source_with_git(&root, std::iter::once(root.as_path()), true, |_| {
            Ok(Some(git.clone()))
        })
    };
    let confirms_absence = "#!/bin/sh\nprintf '%s\\n' 'fatal: not a git repository (or any of the parent directories): .git' >&2\nexit 128\n";
    assert!(matches!(
        observe(confirms_absence).unwrap(),
        Source::OutsideGit { git: Some(_) }
    ));
    for script in [
        "#!/bin/sh\nprintf '/private/another-worktree\\n'\n",
        "#!/bin/sh\nprintf 'fatal: fixture error\\n' >&2\nexit 1\n",
    ] {
        let error = observe(script).err().unwrap();
        assert!(error.contains("did not confirm"), "{error}");
    }
    let error = observe("#!/bin/sh\nexec /bin/sleep 60\n").err().unwrap();
    assert_eq!(
        error,
        "AIRK could not finish checking this folder with Git. Run git status in the folder, then try again."
    );
}

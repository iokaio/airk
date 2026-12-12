// SPDX-License-Identifier: Apache-2.0
//! Native path selection and predecessor discovery fixtures.
use airk_host::user_paths::tests::fixture_paths;
use airk_host::user_paths::{Channel, UserPaths, home, xdg};
use anyhow::{Result, ensure};
use std::ffi::OsString;
use std::path::PathBuf;

#[test]
fn fresh_layout_separates_formats_and_ignores_historical_paths() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    for channel in [Channel::Stable, Channel::Preview] {
        let mut fresh = fixture_paths(owner.path(), channel);
        fresh.select_layout()?;
        assert!(!fresh.legacy_locations);
        assert_eq!(
            fresh.install.file_name().unwrap(),
            channel.leaf("runtime").as_str()
        );
        assert_eq!(
            fresh.data.file_name().unwrap(),
            channel.leaf("index-v1").as_str()
        );
        assert_eq!(
            fresh.state.file_name().unwrap(),
            channel.leaf("service-v1").as_str()
        );
        assert_eq!(fresh.logs, fresh.state.join("logs"));
        assert!(!fresh.install.exists() && !fresh.data.exists());
        let mut existing = fixture_paths(owner.path(), channel);
        std::fs::create_dir(&existing.install)?;
        let predecessor = existing.install.clone();
        existing.select_layout()?;
        assert_eq!(existing.install, fresh.install);
        assert_eq!(existing.data, fresh.data);
        assert!(predecessor.is_dir());
    }
    Ok(())
}
#[test]
fn a_launcher_pointing_to_an_old_layout_does_not_select_live_paths() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let mut paths = fixture_paths(owner.path(), Channel::Stable);
    std::fs::create_dir(&paths.install)?;
    let new_install = owner.path().join("runtime");
    std::fs::create_dir(&new_install)?;
    std::fs::create_dir(&paths.launcher)?;
    let executable = paths
        .launcher
        .join(crate::universal_launcher::launcher_name());
    std::fs::write(&executable, b"owned launcher fixture")?;
    std::fs::write(
        paths.launcher.join(crate::universal_launcher::CONFIG),
        serde_json::to_vec(&crate::universal_launcher::Pointer {
            schema: 1,
            install: paths.install.canonicalize()?,
            launcher_sha256: airk_host::runtime_pair::digest_file(&executable)?,
        })?,
    )?;
    paths.select_layout()?;
    assert!(!paths.legacy_locations);
    assert_eq!(paths.install, new_install);
    assert_eq!(paths.data, owner.path().join("data/index-v1"));
    Ok(())
}

#[test]
fn xdg_absolute_policy_and_separate_channels_do_not_create_directories() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let fake_home = owner.path().join("fictional-user");
    assert_eq!(xdg(None, &fake_home, ".config")?, fake_home.join(".config"));
    assert_eq!(
        xdg(Some(OsString::new()), &fake_home, ".config")?,
        fake_home.join(".config")
    );
    assert_eq!(
        xdg(Some("relative/workspace".into()), &fake_home, ".config")?,
        fake_home.join(".config")
    );
    assert_eq!(
        xdg(Some(owner.path().into()), &fake_home, ".config")?,
        owner.path()
    );
    assert!(!fake_home.exists());
    let stable = UserPaths::discover(Channel::Stable)?;
    let preview = UserPaths::discover(Channel::Preview)?;
    for (left, right) in [
        (stable.install, preview.install),
        (stable.configuration, preview.configuration),
        (stable.data, preview.data),
        (stable.state, preview.state),
        (stable.cache, preview.cache),
        (stable.logs, preview.logs),
    ] {
        assert_ne!(left, right);
        assert!(!left.starts_with(&right) && !right.starts_with(&left));
    }
    Ok(())
}

#[test]
fn native_user_home_child_fixture() -> Result<()> {
    if let Some(expected) = std::env::var_os("AIRK_NATIVE_HOME_FIXTURE") {
        assert_eq!(home()?, PathBuf::from(expected));
        let expected: serde_json::Value =
            serde_json::from_str(&std::env::var("AIRK_NATIVE_PATHS_FIXTURE")?)?;
        assert_eq!(
            serde_json::to_value(UserPaths::discover(Channel::Stable)?)?,
            expected
        );
    }
    Ok(())
}

#[test]
fn native_home_ignores_inherited_workspace_home_overrides() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let fake = owner.path().join("workspace-selected-home");
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command
        .args([
            "--exact",
            "runtime_install::user_paths_tests::native_user_home_child_fixture",
            "--nocapture",
        ])
        .env("AIRK_NATIVE_HOME_FIXTURE", home()?)
        .env(
            "AIRK_NATIVE_PATHS_FIXTURE",
            serde_json::to_string(&UserPaths::discover(Channel::Stable)?)?,
        )
        .env("HOME", &fake)
        .env("USERPROFILE", &fake)
        .env("LOCALAPPDATA", &fake)
        .env("APPDATA", &fake)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let output = airk_host::native_process::without_error_dialogs(|| command.output())?;
    ensure!(
        output.status.success(),
        "native user identity fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!fake.exists());
    Ok(())
}

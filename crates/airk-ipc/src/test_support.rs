// SPDX-License-Identifier: Apache-2.0
//! Private native test fixtures. These helpers never change the calling process's environment.

use anyhow::{Context, Result};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

/// Create scratch beside the test executable, under a verified parent. The
/// inner directory inherits no foreign grants from the runner's TEMP.
pub struct PrivateTempDir {
    _container: tempfile::TempDir,
    path: PathBuf,
}

impl PrivateTempDir {
    pub fn new() -> Result<Self> {
        let executable = env::current_exe()?;
        let parent = executable
            .parent()
            .context("test executable has no parent")?;
        Self::new_in(parent)
    }

    pub fn new_in(parent: &Path) -> Result<Self> {
        #[cfg(windows)]
        crate::endpoint::require_not_writable_by_others(parent)?;
        #[cfg(unix)]
        crate::endpoint::require_protected_parent_handle(&std::fs::File::open(parent)?)?;

        let container = tempfile::Builder::new()
            .prefix("airk-private-fixture-")
            .tempdir_in(parent)?;
        let path = container.path().join("private");
        #[cfg(windows)]
        crate::endpoint::create_root(&path)?;
        #[cfg(unix)]
        crate::endpoint::prepare_root(&path)?;
        crate::endpoint::require_existing_root(&path)?;
        Ok(Self {
            _container: container,
            path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Run the current named libtest case with a private Git home and no inherited
/// Git controls. The outer test returns only after its exact child case passed.
pub fn enter_isolated_git_test() -> bool {
    const HOME_MARKER: &str = "AIRK_TEST_ISOLATED_GIT_HOME";
    let git_variable = |key: &std::ffi::OsStr| {
        key.to_string_lossy()
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("GIT_"))
    };
    let executable = env::current_exe().expect("libtest executable");
    if let Some(home) = env::var_os(HOME_MARKER) {
        assert_eq!(env::var_os("HOME").as_ref(), Some(&home));
        assert_eq!(env::var_os("XDG_CONFIG_HOME").as_ref(), Some(&home));
        assert!(!env::vars_os().any(|(key, _)| git_variable(&key)));
        let home = Path::new(&home);
        let fixture = home.parent().expect("isolated fixture has a parent");
        assert_eq!(fixture.parent(), executable.parent());
        assert_eq!(
            home.file_name().and_then(std::ffi::OsStr::to_str),
            Some("private")
        );
        assert!(
            fixture
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|name| name.starts_with("airk-private-fixture-"))
        );
        crate::endpoint::require_existing_root(home).expect("isolated Git home is owner-only");
        return true;
    }

    let home = PrivateTempDir::new().expect("create isolated Git home");
    let thread = std::thread::current();
    let name = thread.name().expect("a named libtest case");
    let mut child = Command::new(executable);
    for (key, _) in env::vars_os().filter(|(key, _)| git_variable(key)) {
        child.env_remove(key);
    }
    let result = child
        .args(["--exact", name, "--nocapture"])
        .env(HOME_MARKER, home.path())
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path())
        .output()
        .expect("start isolated Git test");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success()
            && stdout.lines().any(|line| line == "running 1 test")
            && stdout
                .lines()
                .any(|line| line.starts_with("test result: ok. 1 passed;")),
        "isolated Git test {name}: {}\n{stdout}\n{}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    false
}

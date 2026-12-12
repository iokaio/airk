// SPDX-License-Identifier: Apache-2.0
//! Private native test fixtures. These helpers never change the calling process's environment.

use airk_process::directory::{ObjectIdentity, OpenedDirectory};
use anyhow::{Context, Result};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Scratch on a pinned, same-user parent with protected ancestry.
pub struct PrivateTempDir {
    parent: OpenedDirectory,
    name: OsString,
    identity: ObjectIdentity,
    path: PathBuf,
}

impl PrivateTempDir {
    pub fn new() -> Result<Self> {
        Self::new_in(&fixture_parent()?)
    }

    /// Source discovery visits ancestor controls. Keep its scratch outside checkouts.
    pub fn outside_checkout() -> Result<Self> {
        let parent = match env::var_os("AIRK_PRIVATE_CENSUS_BASE") {
            Some(parent) => PathBuf::from(parent),
            None => source_fixture_parent()?,
        };
        require_outside_checkout(&parent)?;
        Self::new_in(&parent)
    }

    pub fn new_in(parent_path: &Path) -> Result<Self> {
        let parent = OpenedDirectory::open(parent_path)?;
        crate::endpoint::require_fixture_parent(&parent).map_err(|error| {
            anyhow::anyhow!("fixture parent {}: {error:#}", parent_path.display())
        })?;

        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
        let name = OsString::from(format!(
            "airk-private-fixture-{:032x}",
            u128::from_ne_bytes(bytes)
        ));
        let container = create_private_child(&parent, &name)?;
        let fixture = Self {
            parent,
            identity: container.identity()?,
            path: parent_path.join(&name).join("private"),
            name,
        };
        create_private_child(&container, OsStr::new("private"))?;
        Ok(fixture)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn fixture_parent() -> Result<PathBuf> {
    #[cfg(windows)]
    if let Some(parent) = env::var_os("AIRK_PRIVATE_CENSUS_BASE") {
        return Ok(PathBuf::from(parent));
    }
    #[cfg(target_os = "macos")]
    {
        // Hosted checkouts and the user's home can have ACLs. The per-user
        // temporary directory is outside that ancestry. Resolve the /var alias
        // before the no-follow walk and still require the full fixture policy.
        env::temp_dir()
            .canonicalize()
            .context("resolve the macOS per-user fixture parent")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let executable = env::current_exe()?;
        Ok(executable
            .parent()
            .context("test executable has no parent")?
            .to_owned())
    }
}

fn source_fixture_parent() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        fixture_parent()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let variable = if cfg!(windows) {
            "LOCALAPPDATA"
        } else {
            "HOME"
        };
        env::var_os(variable)
            .map(PathBuf::from)
            .context("no same-user parent for source fixture")
    }
}

fn require_outside_checkout(path: &Path) -> Result<()> {
    anyhow::ensure!(path.is_absolute(), "source fixture parent must be absolute");
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor.join(".git")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("inspect fixture checkout ancestry"),
            Ok(_) => anyhow::bail!("source fixture parent is inside a Git checkout"),
        }
    }
    Ok(())
}

fn create_private_child(parent: &OpenedDirectory, name: &OsStr) -> Result<OpenedDirectory> {
    let child = parent.create_child_directory(name, 0o700, |path| {
        #[cfg(windows)]
        {
            crate::endpoint::create_root(path).map_err(|error| io::Error::other(error.to_string()))
        }
        #[cfg(unix)]
        {
            let _ = path;
            unreachable!("Unix uses rooted mkdirat")
        }
    })?;
    crate::endpoint::require_private_directory_handle(child.as_file())?;
    Ok(child)
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let Some(container) = self.path.parent() else {
            return;
        };
        let checked = self.parent.open_child(&self.name);
        if checked.as_ref().is_ok_and(|directory| {
            directory.identity().ok() == Some(self.identity)
                && crate::endpoint::require_private_directory_handle(directory.as_file()).is_ok()
                && OpenedDirectory::open(container)
                    .and_then(|named| named.identity())
                    .ok()
                    == Some(self.identity)
        }) {
            // Windows cleanup requires our child pin to be released. The
            // verified parent and its ancestor name pins remain held.
            drop(checked);
            let _ = fs::remove_dir_all(container);
        }
    }
}

/// Run the current named libtest case with a private Git home and no inherited
/// Git controls. The outer test returns only after its exact child case passed.
pub fn enter_isolated_git_test() -> bool {
    enter_git_test(false)
}

/// Run the exact source test with private Git controls outside any checkout.
pub fn enter_isolated_source_test() -> bool {
    enter_git_test(true)
}

fn enter_git_test(outside_checkout: bool) -> bool {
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
        let home = Path::new(&home);
        let fixture = home.parent().expect("isolated fixture has a parent");
        if outside_checkout {
            require_outside_checkout(home).expect("Git home outside checkouts");
            assert_eq!(
                env::var_os("GIT_CONFIG_GLOBAL").map(PathBuf::from),
                Some(home.join("git.config"))
            );
            assert_eq!(
                env::var_os("GIT_CONFIG_NOSYSTEM").as_deref(),
                Some(OsStr::new("1"))
            );
            assert!(!env::vars_os().any(|(key, _)| {
                git_variable(&key) && key != "GIT_CONFIG_GLOBAL" && key != "GIT_CONFIG_NOSYSTEM"
            }));
        } else {
            assert!(!env::vars_os().any(|(key, _)| git_variable(&key)));
            let expected = fixture_parent().expect("resolve isolated Git fixture parent");
            assert_eq!(fixture.parent(), Some(expected.as_path()));
        }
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

    let home = if outside_checkout {
        PrivateTempDir::outside_checkout()
    } else {
        PrivateTempDir::new()
    }
    .expect("create isolated Git home");
    let thread = std::thread::current();
    let name = thread.name().expect("a named libtest case");
    let mut child = Command::new(executable);
    for (key, _) in env::vars_os().filter(|(key, _)| git_variable(key)) {
        child.env_remove(key);
    }
    if outside_checkout {
        let excludes = home.path().join("empty-excludes");
        fs::write(&excludes, b"").expect("create empty fixture Git excludes");
        let excludes = excludes.to_str().expect("UTF-8 fixture Git excludes");
        assert!(!excludes.chars().any(char::is_control));
        let escaped = excludes.replace('\\', "/").replace('"', "\\\"");
        let config = home.path().join("git.config");
        fs::write(&config, format!("[core]\nexcludesFile = \"{escaped}\"\n"))
            .expect("create fixture Git config");
        child
            .env("GIT_CONFIG_GLOBAL", config)
            .env("GIT_CONFIG_NOSYSTEM", "1");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_scratch_refuses_foreign_mutation_before_creating() -> Result<()> {
        let fixture = PrivateTempDir::new()?;
        let parent = fixture.path().join("foreign-writable");
        fs::create_dir(&parent)?;
        #[cfg(windows)]
        {
            let status = Command::new("icacls")
                .arg(&parent)
                .args(["/grant", "*S-1-5-32-545:(OI)(CI)(M)", "/q"])
                .status()?;
            assert!(status.success());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o770))?;
        }
        let refusal = PrivateTempDir::new_in(&parent)
            .err()
            .context("writable parent accepted")?;
        assert!(refusal.to_string().contains("foreign mutation"));
        assert_eq!(parent.read_dir()?.count(), 0);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn private_scratch_refuses_an_inheritable_acl_before_creating() -> Result<()> {
        let fixture = PrivateTempDir::new()?;
        let parent = fixture.path().join("acl-parent");
        fs::create_dir(&parent)?;
        let status = Command::new("/bin/chmod")
            .args(["+a", "everyone allow list,directory_inherit"])
            .arg(&parent)
            .status()?;
        assert!(status.success(), "add an ACL to the owned test parent");
        let refusal = PrivateTempDir::new_in(&parent)
            .err()
            .context("parent with an inheritable ACL accepted")?;
        assert!(
            refusal
                .to_string()
                .contains("secret path has an extended ACL")
        );
        assert_eq!(parent.read_dir()?.count(), 0);
        Ok(())
    }

    #[test]
    fn private_scratch_refuses_linked_ancestry_before_creating() -> Result<()> {
        let fixture = PrivateTempDir::new()?;
        let target = fixture.path().join("actual");
        let parent = target.join("empty");
        fs::create_dir_all(&parent)?;
        let link = fixture.path().join("linked");
        #[cfg(windows)]
        {
            let status = Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&link)
                .arg(&target)
                .status()?;
            assert!(status.success());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link)?;
        assert!(PrivateTempDir::new_in(&link.join("empty")).is_err());
        assert_eq!(parent.read_dir()?.count(), 0);
        Ok(())
    }
}

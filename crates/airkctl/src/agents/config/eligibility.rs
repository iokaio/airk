// SPDX-License-Identifier: Apache-2.0
//! Prove that the settings location supports a private recovery archive.
use airk_core::identity::Incarnation;
use airk_process::{
    bounded_command::{CapturedOutput, Invocation, execute_with_stdout},
    directory::OpenedDirectory,
};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const MAX_ANCESTORS: usize = 64;
const MAX_GIT_PATH_FOLDERS: usize = 256;
const PACKAGE_MARKERS: &[&str] = &[
    "Cargo.toml",
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "MANIFEST.in",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];
const PACKAGE_LOCKS: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
];
const MAX_CONTAINER_SCAN_ENTRIES: usize = 4096;

pub(super) struct Eligibility {
    parent: PathBuf,
    source: Source,
    user_level: bool,
    pub transaction: Incarnation,
}

#[derive(PartialEq, Eq)]
enum Source {
    OutsideGit {
        git: Option<PathBuf>,
    },
    Git {
        program: PathBuf,
        root: PathBuf,
        manifests: Vec<(PathBuf, Vec<u8>)>,
    },
}

fn refusal() -> String {
    "The npm payload cannot safely retain a recovery copy outside its packaged files.".into()
}

#[cfg(test)]
pub(super) fn git_program(at: &Path) -> Result<PathBuf, String> {
    installed_git(at)?.ok_or_else(|| "Git is unavailable".to_owned())
}

fn installed_git(at: &Path) -> Result<Option<PathBuf>, String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut search: Vec<_> = std::env::split_paths(&path)
        .take(MAX_GIT_PATH_FOLDERS + 1)
        .collect();
    if search.len() > MAX_GIT_PATH_FOLDERS {
        return Err("Git discovery exceeds its PATH folder limit".into());
    }
    #[cfg(windows)]
    if let Ok(program_files) = airk_process::user_folders::program_files() {
        search.push(program_files.join("Git/cmd"));
    }
    #[cfg(unix)]
    search.extend(
        [
            "/usr/bin",
            "/usr/local/bin",
            "/opt/homebrew/bin",
            "/opt/local/bin",
        ]
        .map(PathBuf::from),
    );
    resolve_git_path(at, search.into_iter())
}

fn resolve_git_path(
    at: &Path,
    search: impl Iterator<Item = PathBuf>,
) -> Result<Option<PathBuf>, String> {
    let cwd = std::env::current_dir().map_err(|_| "Cannot identify current directory")?;
    let mut worktrees = Vec::new();
    for start in [at, cwd.as_path()] {
        for directory in start.ancestors().take(MAX_ANCESTORS + 1) {
            if fs::symlink_metadata(directory.join(".git")).is_ok() {
                worktrees.push(
                    directory
                        .canonicalize()
                        .map_err(|_| "Cannot resolve Git worktree")?,
                );
                break;
            }
        }
    }
    let mut shadowed = false;
    for directory in search {
        if !directory.is_absolute() {
            continue;
        }
        let candidate = directory.join(if cfg!(windows) { "git.exe" } else { "git" });
        match fs::symlink_metadata(&candidate) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Cannot inspect Git candidate: {error}")),
        }
        let candidate = candidate
            .canonicalize()
            .map_err(|_| "Cannot resolve Git executable")?;
        if !candidate.is_file() {
            return Err("Git candidate is not a regular executable file".into());
        }
        if worktrees.iter().any(|root| candidate.starts_with(root)) {
            shadowed = true;
            continue;
        }
        return Ok(Some(candidate));
    }
    if shadowed {
        return Err("Git executable was found only inside a source worktree".into());
    }
    Ok(None)
}

const IGNORED_GIT_VARIABLES: &[&str] = &[
    "GIT_ASKPASS",
    "GIT_EDITOR",
    "GIT_SEQUENCE_EDITOR",
    "GIT_PAGER",
    "GIT_TERMINAL_PROMPT",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_AUTHOR_DATE",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
    "GIT_COMMITTER_DATE",
];

fn check_git_environment() -> Result<(), String> {
    for (name, _) in std::env::vars_os() {
        let display = name.to_string_lossy();
        let key = if cfg!(windows) {
            display.to_ascii_uppercase().into()
        } else {
            display.clone()
        };
        if key.starts_with("GIT_") && !IGNORED_GIT_VARIABLES.contains(&key.as_ref()) {
            return Err(format!(
                "Inherited Git variable {} prevents checking archive eligibility",
                display.escape_debug()
            ));
        }
    }
    Ok(())
}
fn git(
    program: &Path,
    at: &Path,
    args: &[&str],
    input: Option<Vec<u8>>,
) -> Result<CapturedOutput, String> {
    check_git_environment()?;
    let directory = at.to_str().ok_or("Git worktree path is not UTF-8")?;
    let directory = if cfg!(windows) {
        directory.strip_prefix(r"\\?\").unwrap_or(directory)
    } else {
        directory
    };
    let mut arguments = vec![
        "--no-optional-locks",
        "-c",
        "core.fsmonitor=false",
        "-C",
        directory,
    ];
    arguments.extend_from_slice(args);
    let mut invocation = Invocation::new(program, &arguments);
    invocation.env.insert("LC_ALL".into(), "C".into());
    invocation
        .env
        .insert("GIT_DISCOVERY_ACROSS_FILESYSTEM".into(), "1".into());
    invocation.input = input;
    invocation.remove_env = IGNORED_GIT_VARIABLES.to_vec();
    execute_with_stdout(&invocation, Duration::from_secs(5))
        .map_err(|_| {
            "AIRK could not finish checking this folder with Git. Run git status in the folder, then try again."
                .into()
        })
}

fn git_stdout(
    program: &Path,
    at: &Path,
    args: &[&str],
    input: Option<Vec<u8>>,
) -> Result<String, String> {
    let result = git(program, at, args, input)?;
    if !result.output.success || result.output.text != result.stdout {
        return Err(format!(
            "Git {} did not confirm archive eligibility",
            args[0]
        ));
    }
    Ok(result.stdout)
}

#[derive(Default)]
struct Markers {
    closest_worktree: Option<PathBuf>,
    package: Option<PathBuf>,
}

fn marker(directory: &Path, name: &str) -> Result<bool, String> {
    let path = directory.join(name);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Cannot inspect marker {}: {error}", path.display())),
        Ok(info) => {
            #[cfg(windows)]
            let redirected = {
                use std::os::windows::fs::MetadataExt;
                info.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let redirected = info.file_type().is_symlink();
            if redirected || !(info.is_dir() || info.is_file()) {
                return Err(format!(
                    "Marker {} is redirected or ambiguous",
                    path.display()
                ));
            }
            Ok(true)
        }
    }
}

fn ancestor_markers<'a>(
    parent: &Path,
    ancestors: impl Iterator<Item = &'a Path>,
    user_level: bool,
) -> Result<Markers, String> {
    // Keep the exact, no-follow directory chain pinned during observations.
    let _parent = OpenedDirectory::open(parent).map_err(|error| {
        format!("Cannot inspect the settings folder without following redirects: {error}")
    })?;
    let mut found = Markers::default();
    for (depth, directory) in ancestors.enumerate() {
        if depth > MAX_ANCESTORS {
            return Err("Settings folder ancestry exceeds the archive proof limit".into());
        }
        if marker(directory, ".git")? && found.closest_worktree.is_none() {
            found.closest_worktree = Some(directory.to_path_buf());
        }
        if marker(directory, "HEAD")?
            && (marker(directory, "objects")?
                || marker(directory, "refs")?
                || marker(directory, "packed-refs")?)
        {
            return Err(format!(
                "A bare or ambiguous Git repository was found at {}",
                directory.display()
            ));
        }
        if user_level || found.closest_worktree.is_some() {
            continue;
        }
        for name in PACKAGE_MARKERS
            .iter()
            .copied()
            .chain(["package.json"])
            .chain(PACKAGE_LOCKS.iter().copied())
        {
            if marker(directory, name)? && found.package.is_none() {
                found.package = Some(directory.join(name));
            }
        }
    }
    Ok(found)
}

fn source(parent: &Path, user_level: bool) -> Result<Source, String> {
    check_git_environment()?;
    source_with_git(parent, parent.ancestors(), user_level, installed_git)
}

fn source_with_git<'a>(
    parent: &Path,
    ancestors: impl Iterator<Item = &'a Path>,
    user_level: bool,
    locate: impl FnOnce(&Path) -> Result<Option<PathBuf>, String>,
) -> Result<Source, String> {
    let markers = ancestor_markers(parent, ancestors, user_level)?;
    let installed = locate(parent)?;
    match (markers.closest_worktree, installed) {
        (None, installed) => {
            if let Some(package) = markers.package {
                return Err(format!(
                    "Package marker {} prevents an outside-Git edit",
                    package.display()
                ));
            }
            if let Some(program) = &installed {
                let result = git(program, parent, &["rev-parse", "--show-toplevel"], None)?;
                if result.output.success
                    || !result.stdout.is_empty()
                    || result.output.text.trim()
                        != "fatal: not a git repository (or any of the parent directories): .git"
                {
                    return Err(
                        "Git did not confirm that the settings folder is outside every repository"
                            .into(),
                    );
                }
            }
            Ok(Source::OutsideGit { git: installed })
        }
        (Some(_), None) => {
            Err("A Git marker was found, but no trusted Git executable is available".into())
        }
        (Some(expected), Some(program)) => {
            let output = git_stdout(&program, parent, &["rev-parse", "--show-toplevel"], None)?;
            let root = Path::new(output.trim())
                .canonicalize()
                .map_err(|_| "Cannot resolve the Git worktree reported by Git")?;
            if output.trim().lines().count() != 1 || root != expected || !parent.starts_with(&root)
            {
                return Err("Git disagrees with the inspected worktree markers".into());
            }
            let manifests = manifests(parent, &root)?;
            Ok(Source::Git {
                program,
                root,
                manifests,
            })
        }
    }
}

fn literal(path: &str) -> Result<String, String> {
    let path = path.trim_end_matches('/');
    if path.is_empty()
        || path.len() > 4096
        || path.contains(['\\', ':', '*', '?', '[', ']', '{', '}', '!', '\0'])
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(refusal());
    }
    Ok(path.to_owned())
}

fn intersects(left: &str, right: &str) -> bool {
    let left = left.to_ascii_lowercase();
    let right = right.to_ascii_lowercase();
    left == right
        || left
            .strip_prefix(right.as_str())
            .is_some_and(|tail| tail.starts_with('/'))
        || right
            .strip_prefix(left.as_str())
            .is_some_and(|tail| tail.starts_with('/'))
}

fn npm_excludes(root: &Path, archive: &Path, bytes: &[u8]) -> Result<(), String> {
    let package: Value = serde_json::from_slice(bytes).map_err(|_| refusal())?;
    if package.get("packageManager").and_then(Value::as_str) != Some("npm@11.12.1") {
        return Err(refusal());
    }
    if [
        "prepack",
        "prepare",
        "postpack",
        "prepublish",
        "prepublishOnly",
        "publish",
        "postpublish",
    ]
    .iter()
    .any(|hook| {
        package
            .get("scripts")
            .and_then(|scripts| scripts.get(*hook))
            .is_some()
    }) {
        return Err(refusal());
    }
    if package.get("bundleDependencies").is_some()
        || package.get("bundledDependencies").is_some()
        || package.get("workspaces").is_some()
        || package.get("publishConfig").is_some()
    {
        return Err(refusal());
    }
    let archive = archive
        .strip_prefix(root)
        .map_err(|_| refusal())?
        .to_str()
        .ok_or_else(refusal)?;
    let archive = if cfg!(windows) {
        archive.replace('\\', "/")
    } else {
        archive.to_owned()
    };
    let archive = literal(&archive)?;
    let files = package["files"]
        .as_array()
        .filter(|files| files.len() <= 256)
        .ok_or_else(refusal)?;
    let mut included = Vec::new();
    for entry in files {
        included.push(literal(entry.as_str().ok_or_else(refusal)?)?);
    }
    if let Some(main) = package.get("main") {
        included.push(literal(main.as_str().ok_or_else(refusal)?)?);
    }
    // The pinned npm-packlist also requires browser entry points even though
    // the summary npm files documentation lists only main/bin.
    if let Some(browser) = package.get("browser") {
        included.push(literal(browser.as_str().ok_or_else(refusal)?)?);
    }
    if package.get("man").is_some() || package.pointer("/directories/man").is_some() {
        return Err(refusal());
    }
    if let Some(bin) = package.get("bin") {
        match bin {
            Value::String(path) => included.push(literal(path)?),
            Value::Object(paths) if paths.len() <= 128 => {
                for path in paths.values() {
                    included.push(literal(path.as_str().ok_or_else(refusal)?)?);
                }
            }
            _ => return Err(refusal()),
        }
    }
    if let Some(path) = package.pointer("/directories/bin") {
        included.push(literal(path.as_str().ok_or_else(refusal)?)?);
    }
    for included in included {
        if intersects(&included, &archive) {
            return Err(refusal());
        }
        let path = root.join(included);
        match fs::symlink_metadata(&path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(refusal());
                }
                let canonical = path.canonicalize().map_err(|_| refusal())?;
                if !canonical.starts_with(root)
                    || airk_core::source_policy::retained_agent_edit_path(
                        &canonical.to_string_lossy(),
                    )
                {
                    return Err(refusal());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err(refusal()),
        }
    }
    Ok(())
}

fn manifests(parent: &Path, root: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>, String> {
    let archive = parent.join(".airk/agent-edits");
    let mut result = Vec::new();
    let mut lock = None;
    for (depth, directory) in parent.ancestors().enumerate() {
        if depth > MAX_ANCESTORS || !directory.starts_with(root) {
            return Err(refusal());
        }
        for &unsupported in PACKAGE_MARKERS {
            if marker(directory, unsupported)? {
                return Err(format!(
                    "Package marker {} requires manual editing",
                    directory.join(unsupported).display()
                ));
            }
        }
        if lock.is_none() {
            for name in PACKAGE_LOCKS {
                if marker(directory, name)? {
                    lock = Some(directory.join(name));
                    break;
                }
            }
        }
        let path = directory.join("package.json");
        match super::io::read_config(&path) {
            Ok(Some(bytes)) if bytes.len() <= 128 * 1024 => {
                npm_excludes(directory, &archive, bytes.as_bytes())?;
                result.push((path, bytes.into_bytes()));
            }
            Ok(None) => (),
            _ => return Err(refusal()),
        }
        if directory == root {
            break;
        }
    }
    if result.is_empty() {
        if let Some(lock) = lock {
            return Err(format!(
                "Package marker {} requires manual editing",
                lock.display()
            ));
        }
        check_container_files(parent, root)?;
    }
    Ok(result)
}

fn check_container_files(parent: &Path, root: &Path) -> Result<(), String> {
    let directories = parent
        .ancestors()
        .take_while(|folder| folder.starts_with(root));
    let mut remaining = MAX_CONTAINER_SCAN_ENTRIES;
    for directory in directories {
        let entries = fs::read_dir(directory).map_err(|error| {
            format!(
                "Cannot check container files at {}: {error}",
                directory.display()
            )
        })?;
        for entry in entries {
            remaining = remaining
                .checked_sub(1)
                .ok_or("Container file inspection exceeds the archive proof limit")?;
            let entry =
                entry.map_err(|error| format!("Cannot inspect container file names: {error}"))?;
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if container_file(&name) {
                return Err(format!(
                    "Container build file {} requires manual editing",
                    entry.path().display()
                ));
            }
        }
    }
    Ok(())
}

fn container_file(name: &str) -> bool {
    matches!(name, "dockerfile" | "containerfile")
        || name.starts_with("dockerfile.")
        || name.ends_with(".dockerfile")
        || name.starts_with("containerfile.")
        || [".yml", ".yaml"].into_iter().any(|suffix| {
            name.strip_suffix(suffix).is_some_and(|stem| {
                matches!(
                    stem,
                    "compose" | "docker-compose" | "compose.override" | "docker-compose.override"
                )
            })
        })
}

impl Eligibility {
    /// Prove the source context and inspect the index before creating anything.
    pub fn review(parent: &Path, user_level: bool) -> Result<Self, String> {
        let source = source(parent, user_level)?;
        let checked = Self {
            parent: parent.to_path_buf(),
            source,
            user_level,
            transaction: crate::journal::mint().map_err(|error| error.message)?,
        };
        checked.require_untracked()?;
        Ok(checked)
    }

    fn archive_path(&self, root: &Path) -> Result<String, String> {
        let relative = self
            .parent
            .strip_prefix(root)
            .map_err(|_| "Settings folder left the reviewed Git worktree")?
            .to_str()
            .ok_or("Settings folder path is not UTF-8")?;
        if !cfg!(windows) && relative.contains('\\') {
            return Err(
                "Settings folder path cannot be represented for the Git index check".into(),
            );
        }
        let relative = if cfg!(windows) {
            relative.replace('\\', "/")
        } else {
            relative.to_owned()
        };
        if relative.is_empty() {
            Ok(".airk/agent-edits".into())
        } else {
            Ok(format!("{relative}/.airk/agent-edits"))
        }
    }

    pub fn require_untracked(&self) -> Result<(), String> {
        if let Source::Git { program, root, .. } = &self.source {
            let base = self.archive_path(root)?;
            // Check physical aliases on filesystems supported with case-insensitive names.
            let magic = if cfg!(any(windows, target_os = "macos")) {
                "icase,literal"
            } else {
                "literal"
            };
            let tracked = git_stdout(
                program,
                root,
                &[
                    "ls-files",
                    "-z",
                    "--cached",
                    "--",
                    &format!(":({magic}){base}"),
                ],
                None,
            )?;
            if !tracked.is_empty() {
                return Err("The Git index already tracks files in .airk/agent-edits".into());
            }
        }
        Ok(())
    }

    pub fn revalidate(&self) -> Result<(), String> {
        if source(&self.parent, self.user_level)? != self.source {
            return Err("The reviewed Git or package context changed before the edit".into());
        }
        self.require_untracked()?;
        if let Source::Git { program, root, .. } = &self.source {
            let base = self.archive_path(root)?;
            let paths = BTreeSet::from([
                format!("{base}/.gitignore"),
                format!("{base}/v1/owner.json"),
                format!("{base}/v1/{}/receipt.json", self.transaction),
                format!("{base}/v1/{}/prepared", self.transaction),
                format!("{base}/v1/{}/before", self.transaction),
            ]);
            let mut input = Vec::new();
            for path in &paths {
                input.extend_from_slice(path.as_bytes());
                input.push(0);
            }
            let result = git(
                program,
                root,
                &["check-ignore", "--no-index", "-z", "--stdin"],
                Some(input),
            )?;
            let ignored: BTreeSet<_> = result
                .stdout
                .split_terminator('\0')
                .map(str::to_owned)
                .collect();
            if !result.output.success
                || result.output.text != result.stdout
                || !result.stdout.ends_with('\0')
                || ignored != paths
            {
                return Err(
                    "Git does not ignore every AIRK recovery path under .airk/agent-edits".into(),
                );
            }
            self.require_untracked()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

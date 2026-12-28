// SPDX-License-Identifier: Apache-2.0
//! Qualify the Git control directory of a selected worktree or submodule.
//! A marker supplies a locator, never authority to read sources at that locator.
use super::{MAX_FILE_BYTES, ProtectedIgnore, entry, is_alias};
use crate::native_name_boundary::NativeNameBoundaryUnavailable;
use anyhow::{Context, Result, ensure};
use std::{
    fmt,
    path::{Component, Path, PathBuf},
};

#[cfg(test)]
mod tests;

const MARKER_LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GitReferenceFailure {
    Broken,
    Unsupported,
    NameEquivalence,
    Unreadable,
}

impl GitReferenceFailure {
    pub fn code(self) -> &'static str {
        match self {
            Self::Broken => "ignore_control_git_reference",
            Self::Unsupported => "ignore_control_git_layout",
            Self::NameEquivalence => "ignore_control_git_name_equivalence",
            Self::Unreadable => "ignore_control_git_unreadable",
        }
    }
}

impl fmt::Display for GitReferenceFailure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Broken => "AIRK could not check the Git link of this worktree or submodule, so it did not index the folder. Run git status there to see if the link is broken.",
            Self::Unsupported => "AIRK cannot use exclusions with this Git folder layout yet, so it did not index the folder. Remove the exclusions of this folder to index it.",
            Self::NameEquivalence => "AIRK cannot use exclusions with this Git folder yet, because the names of its folders contain letters that AIRK cannot compare safely. AIRK did not index the folder.",
            Self::Unreadable => "AIRK could not read the Git files of this folder. Another program may be using them. Try again shortly.",
        })
    }
}

impl std::error::Error for GitReferenceFailure {}

/// Preserve the capture error for private diagnostics and typed retry checks.
pub(super) fn capture_failure(error: anyhow::Error) -> anyhow::Error {
    let boundary = error.downcast_ref::<NativeNameBoundaryUnavailable>();
    let outcome = match boundary.map(NativeNameBoundaryUnavailable::reason) {
        Some("ancestor_open") => boundary
            .and_then(NativeNameBoundaryUnavailable::native_open_code)
            .map_or(GitReferenceFailure::Unreadable, ancestor_open_failure),
        Some("unicode_name_equivalence") => GitReferenceFailure::NameEquivalence,
        Some(
            "aliased_ignore_control"
            | "redirected_directory"
            | "not_directory"
            | "invalid_locator"
            | "invalid_root"
            | "invalid_component"
            | "ancestor_budget"
            | "unsupported_filesystem"
            | "sensitive_or_unknown_case_mode"
            | "casefold_directory"
            | "excluded_ignore_control"
            | "ignore_control_budget"
            | "ignore_control_encoding"
            | "ignore_control_pattern",
        ) => GitReferenceFailure::Unsupported,
        _ => GitReferenceFailure::Unreadable,
    };
    error.context(outcome)
}

fn ancestor_open_failure(code: i32) -> GitReferenceFailure {
    #[cfg(unix)]
    if code == libc::ELOOP {
        return GitReferenceFailure::Unsupported;
    }
    match std::io::Error::from_raw_os_error(code).kind() {
        std::io::ErrorKind::NotADirectory => GitReferenceFailure::Unsupported,
        std::io::ErrorKind::NotFound => GitReferenceFailure::Broken,
        _ => GitReferenceFailure::Unreadable,
    }
}

use GitReferenceFailure::{Broken, NameEquivalence, Unsupported};

/// Git writes a one-line locator. Its bytes are never part of an error.
fn line(text: &str) -> Result<&str> {
    let text = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(text);
    ensure!(
        !text.trim().is_empty() && !text.chars().any(char::is_control),
        Broken
    );
    Ok(text)
}

/// Normalize the verbatim drive spelling that Windows canonicalization can
/// produce. Reject other namespaces before they can reach a filesystem API.
fn local_path(path: &Path) -> Result<&Path> {
    let text = path.to_str().ok_or(NameEquivalence)?;
    ensure!(!text.starts_with("//"), Unsupported);
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let disk = |path: &Path| {
            matches!(
                path.components().next(),
                Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
            ) && path.is_absolute()
        };
        if let Some(tail) = text.strip_prefix(r"\\?\") {
            let normal = Path::new(tail);
            ensure!(disk(normal), Unsupported);
            return Ok(normal);
        }
        ensure!(
            !matches!(path.components().next(), Some(Component::Prefix(_))) || disk(path),
            Unsupported
        );
    }
    #[cfg(not(windows))]
    ensure!(!text.contains('\\'), Unsupported);
    Ok(path)
}

/// Only leading relative ascents are part of a supported Git locator. An
/// ascent after a descent could cancel a directory we never qualified.
fn resolve(base: &Path, written: &str) -> Result<PathBuf> {
    let target = local_path(Path::new(written))?;
    let absolute = target.is_absolute();
    ensure!(absolute || !target.has_root(), Unsupported);
    let mut path = if absolute {
        PathBuf::new()
    } else {
        local_path(base)?.to_path_buf()
    };
    let mut descended = absolute;
    for part in target.components() {
        match part {
            Component::ParentDir => ensure!(!descended && path.pop(), Unsupported),
            Component::CurDir if !descended => (),
            Component::CurDir => return Err(Unsupported.into()),
            Component::Normal(name) => {
                #[cfg(windows)]
                require_disk_component(name.to_str().ok_or(NameEquivalence)?)?;
                descended = true;
                path.push(name);
            }
            Component::Prefix(_) | Component::RootDir => path.push(part),
        }
    }
    ensure!(path.is_absolute(), Unsupported);
    Ok(path)
}

#[cfg(windows)]
fn require_disk_component(name: &str) -> Result<()> {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let device = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
        || stem.get(..3).is_some_and(|prefix| {
            (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
                && matches!(
                    stem.get(3..),
                    Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
                )
        });
    ensure!(
        !device
            && !name.ends_with([' ', '.'])
            && !name.contains([':', '"', '<', '>', '|', '*', '?']),
        Unsupported
    );
    Ok(())
}

fn agrees(found: &Path, expected: &Path) -> bool {
    found == expected
        || cfg!(any(windows, target_os = "macos"))
            && found.components().count() == expected.components().count()
            && found.components().zip(expected.components()).all(|(a, b)| {
                a.as_os_str()
                    .as_encoded_bytes()
                    .eq_ignore_ascii_case(b.as_os_str().as_encoded_bytes())
            })
}

pub(super) fn at_or_below(path: &Path, metadata: &Path) -> bool {
    match (local_path(path), local_path(metadata)) {
        (Ok(path), Ok(metadata)) => path.ancestors().any(|parent| agrees(parent, metadata)),
        _ => false,
    }
}

fn core_worktree(config: &str) -> Result<&str> {
    let mut core = false;
    let mut value = None;
    for raw in config.lines() {
        let text = raw.trim();
        if text.is_empty() || text.starts_with(['#', ';']) {
            continue;
        }
        // An include or continued line can change the effective backlink.
        ensure!(!text.ends_with('\\'), Unsupported);
        if let Some(section) = text.strip_prefix('[') {
            let (section, tail) = section.split_once(']').ok_or(Unsupported)?;
            let tail = tail.trim_start();
            ensure!(tail.is_empty() || tail.starts_with(['#', ';']), Unsupported);
            let section = section.trim();
            let name = section
                .split([' ', '\t', '.', '"'])
                .next()
                .ok_or(Unsupported)?;
            ensure!(
                !name.eq_ignore_ascii_case("include") && !name.eq_ignore_ascii_case("includeif"),
                Unsupported
            );
            core = section.eq_ignore_ascii_case("core");
        } else if core {
            let key = text
                .split([' ', '\t', '=', '#', ';'])
                .next()
                .ok_or(Unsupported)?;
            if !key.eq_ignore_ascii_case("worktree") {
                continue;
            }
            ensure!(value.is_none(), Unsupported);
            let path = text
                .strip_prefix(key)
                .ok_or(Unsupported)?
                .trim_start()
                .strip_prefix('=')
                .ok_or(Unsupported)?
                .trim();
            let path = if let Some(quoted) = path.strip_prefix('"') {
                let (path, tail) = quoted.split_once('"').ok_or(Unsupported)?;
                let tail = tail.trim_start();
                ensure!(tail.is_empty() || tail.starts_with(['#', ';']), Unsupported);
                path
            } else {
                ensure!(!path.contains(['"', '#', ';']), Unsupported);
                path
            };
            ensure!(!path.contains('\\'), Unsupported);
            value = Some(line(path)?);
        }
    }
    // Git can store the setting in a different config layout.
    value.ok_or_else(|| Unsupported.into())
}

#[cfg(windows)]
fn local_drive(drive_type: u32) -> Result<()> {
    match drive_type {
        2 | 3 | 5 | 6 => Ok(()),
        1 => Err(Broken.into()),
        4 => Err(Unsupported.into()),
        _ => Err(GitReferenceFailure::Unreadable.into()),
    }
}

/// Git references require the strict native boundary throughout the locator.
pub(super) fn qualify(path: &Path, directory: bool) -> Result<()> {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

        let path = local_path(path)?;
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return Err(Unsupported.into());
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return Err(Unsupported.into());
        };
        let drive = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
        // SAFETY: a live, nul-terminated drive root of four UTF-16 units.
        local_drive(unsafe { GetDriveTypeW(drive.as_ptr()) })?;
    }
    crate::control_capture::strict_path(path, &Default::default())
        .and_then(|captured| captured.qualify(directory))
        .map_err(capture_failure)
}

pub(super) fn canonical_control_file(path: &Path) -> Result<PathBuf> {
    path.canonicalize().context("Git control path")
}

fn canonical_control_directory(path: &Path) -> Result<PathBuf> {
    path.canonicalize()
        .context("Git control directory")
        .map_err(capture_failure)
}

fn metadata(path: &Path) -> Result<Option<std::fs::Metadata>> {
    entry(path)
        .context("Git control metadata")
        .map_err(capture_failure)
}

/// Recognize an administrative directory when the source was selected
/// directly below it, without a referring marker in one of its ancestors.
pub(super) fn is_repository_directory(path: &Path) -> bool {
    let matches = |name, is_dir| {
        entry(&path.join(name)).is_ok_and(|found| {
            found.is_some_and(|entry| {
                !is_alias(&entry)
                    && if is_dir {
                        entry.is_dir()
                    } else {
                        entry.is_file()
                    }
            })
        })
    };
    matches("objects", true)
        && matches("refs", true)
        && matches("HEAD", false)
        && matches("config", false)
}

fn record_directory(matcher: &ProtectedIgnore, directory: &Path) -> Result<()> {
    qualify(directory, true)?;
    let metadata = metadata(directory)?.ok_or(Broken)?;
    ensure!(metadata.is_dir() && !is_alias(&metadata), Unsupported);
    if let Some(controls) = &matcher.controls {
        controls
            .directory_qualified(directory)
            .map_err(capture_failure)?;
    }
    Ok(())
}

fn require_plain_repository(matcher: &ProtectedIgnore, directory: &Path) -> Result<()> {
    record_directory(matcher, directory)?;
    let shared = directory.join("commondir");
    ensure!(metadata(&shared)?.is_none(), Unsupported);
    if let Some(controls) = &matcher.controls {
        controls
            .absent_qualified(&shared)
            .map_err(capture_failure)?;
    }
    // HEAD proves the layout by entry type. Its contents do not affect ignores.
    let head = metadata(&directory.join("HEAD"))?.ok_or(Broken)?;
    ensure!(head.is_file() && !is_alias(&head), Unsupported);
    Ok(())
}

fn required(matcher: &mut ProtectedIgnore, path: &Path, limit: usize) -> Result<String> {
    matcher
        .reference_control(path, limit)
        .map_err(capture_failure)?
        .ok_or_else(|| Broken.into())
}

fn worktree_common(
    matcher: &mut ProtectedIgnore,
    git: &Path,
    marker: &Path,
    common: &Path,
) -> Result<()> {
    record_directory(matcher, git)?;
    let backlink = required(matcher, &git.join("gitdir"), MARKER_LIMIT)?;
    ensure!(agrees(&resolve(git, line(&backlink)?)?, marker), Broken);
    let shared = required(matcher, &git.join("commondir"), MARKER_LIMIT)?;
    ensure!(agrees(&resolve(git, line(&shared)?)?, common), Broken);
    require_plain_repository(matcher, common)
}

/// A linked container contributes only after its record was proved earlier
/// in the ancestor walk.
fn containing_repository(
    matcher: &ProtectedIgnore,
    directory: &Path,
    git: &Path,
) -> Option<(PathBuf, bool)> {
    fn owns_module(container: &Path, git: &Path) -> bool {
        git.strip_prefix(container.join("modules"))
            .is_ok_and(|suffix| suffix.components().next().is_some())
    }
    for ancestor in directory.ancestors().skip(1) {
        if let Some(worktree) = matcher.git_worktrees.get(ancestor)
            && owns_module(worktree, git)
        {
            return Some((worktree.clone(), true));
        }
        let plain = ancestor.join(".git");
        if owns_module(&plain, git) {
            return Some((plain, false));
        }
    }
    None
}

/// Only the bounded ignore file affects matching. None of these inputs
/// admits a source at the Git locator.
pub(super) fn excludes(
    matcher: &mut ProtectedIgnore,
    directory: &Path,
    marker: &Path,
    in_metadata: bool,
) -> Result<PathBuf> {
    let marker_text = required(matcher, marker, MARKER_LIMIT)?;
    let written = line(&marker_text)?.strip_prefix("gitdir: ").ok_or(Broken)?;
    let directory = local_path(directory)?;
    let git = resolve(directory, written)?;
    let common = if let Some(common) = git
        .parent()
        .filter(|parent| parent.ends_with("worktrees"))
        .and_then(Path::parent)
    {
        worktree_common(matcher, &git, local_path(marker)?, common)?;
        matcher
            .git_worktrees
            .insert(directory.to_path_buf(), git.clone());
        matcher.git_checkouts.insert(directory.to_path_buf());
        common.to_path_buf()
    } else if let Some((container, linked)) = containing_repository(matcher, directory, &git) {
        if !linked {
            require_plain_repository(matcher, &container)?;
        }
        require_plain_repository(matcher, &git)?;
        // Git can override core.worktree in this separate file.
        ensure!(
            metadata(&git.join("config.worktree"))?.is_none(),
            Unsupported
        );
        let config = required(matcher, &git.join("config"), MAX_FILE_BYTES)?;
        ensure!(
            agrees(&resolve(&git, core_worktree(&config)?)?, directory),
            Broken
        );
        matcher.git_checkouts.insert(directory.to_path_buf());
        git
    } else {
        ensure!(
            !in_metadata && git != directory && git.starts_with(directory),
            Unsupported
        );
        require_plain_repository(matcher, &git)?;
        git
    };
    let exclude = common.join("info").join("exclude");
    qualify(&exclude, false)?;
    let physical = canonical_control_directory(&common)?;
    matcher
        .git_metadata
        .insert(local_path(&physical)?.to_path_buf());
    matcher.git_metadata.insert(common);
    Ok(exclude)
}

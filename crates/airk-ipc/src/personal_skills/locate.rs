// SPDX-License-Identifier: Apache-2.0
//! The one way from a client's folder path to a directory that AIRK may look
//! into. It never passes through a link.
use super::{plan::shown, records::is_stage_name, refused, tree::Place};
use crate::endpoint::require_unshared_handle;
use airk_core::personal_skills::SkillRefusal;
use airk_process::directory::{DirectoryHandles, EntryKind};
use std::{
    io,
    path::{Component, Path, PathBuf},
};

/// A folder, or its deepest existing ancestor and the names below it.
pub(super) struct Located {
    /// As the file system itself spells it.
    pub path: PathBuf,
    pub nearest: Place,
    /// Empty when the folder exists.
    pub missing: Vec<String>,
}

/// Refuses a path that no operation accepts. Reads nothing.
pub(super) fn require_plain(path: &Path) -> Result<(), SkillRefusal> {
    if !is_plain(path) {
        return Err(refused(
            "skill_folder_invalid",
            "The client's folder must be an absolute path on a local drive, without '..' or a reserved name. Check CLAUDE_CONFIG_DIR and COPILOT_HOME.",
        ));
    }
    outside_staging(path)
}

pub(super) fn locate(path: &Path, handles: &mut DirectoryHandles) -> Result<Located, SkillRefusal> {
    require_plain(path)?;
    // From the top down, so that nothing is looked at through a link.
    let (above, names): (Vec<_>, Vec<_>) = path
        .components()
        .partition(|part| !matches!(part, Component::Normal(_)));
    let root: PathBuf = above.iter().collect();
    let mut nearest = Place {
        dir: handles
            .open(&root)
            .map_err(|error| unavailable(&root, &error))?,
        path: root,
    };
    let mut missing = Vec::new();
    for part in names {
        let Some(name) = part.as_os_str().to_str() else {
            return Err(unavailable(path, &io::ErrorKind::InvalidInput.into()));
        };
        if missing.is_empty() {
            match handles.open_child(&nearest.dir, part.as_os_str()) {
                Ok(dir) => {
                    nearest = Place {
                        dir,
                        path: nearest.path.join(name),
                    };
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    let at = nearest.path.join(name);
                    if matches!(nearest.kind(name), Ok(Some(EntryKind::Redirected))) {
                        return Err(refused(
                            "skill_folder_redirected",
                            format!(
                                "{} is a link to another place, and AIRK does not follow it.",
                                shown(&at)
                            ),
                        ));
                    }
                    return Err(unavailable(&at, &error));
                }
            }
        }
        missing.push(name.to_owned());
    }
    let nearest =
        respelled(&nearest, handles).map_err(|error| unavailable(&nearest.path, &error))?;
    let path = missing
        .iter()
        .fold(nearest.path.clone(), |path, name| path.join(name));
    // Windows opens the same folder under other spellings.
    outside_staging(&path)?;
    Ok(Located {
        path,
        nearest,
        missing,
    })
}

/// No operation works inside a staging folder, whoever left it there.
fn outside_staging(path: &Path) -> Result<(), SkillRefusal> {
    if path.iter().any(is_stage_name) {
        return Err(refused(
            "skill_folder_invalid",
            format!(
                "{} is inside a staging folder of AIRK, so AIRK does not manage skills there. Check CLAUDE_CONFIG_DIR and COPILOT_HOME.",
                shown(path)
            ),
        ));
    }
    Ok(())
}

impl Located {
    /// No other account may change the folder or an ancestor, up to the
    /// profile folder. Outside the profile this covers the folder and the
    /// directory that holds it.
    pub fn require_unshared(&self, home: &Place) -> Result<(), SkillRefusal> {
        let refuse = |path: &Path, error: &anyhow::Error| {
            refused(
                "skill_folder_unsafe",
                format!(
                    "{} is not safe for skills: {error}. AIRK does not read or change skills there.",
                    shown(path)
                ),
            )
        };
        let folders = std::iter::once(self.nearest.dir.as_file())
            .chain(self.nearest.dir.ancestor_files())
            .zip(self.nearest.path.ancestors());
        let inside = self.nearest.path.starts_with(&home.path);
        let covered = |index: usize, path: &Path| {
            if inside {
                path.starts_with(&home.path)
            } else {
                index < 2
            }
        };
        for (index, (folder, path)) in folders.enumerate() {
            if !covered(index, path) {
                break;
            }
            require_unshared_handle(folder).map_err(|error| refuse(path, &error))?;
        }
        Ok(())
    }
}

/// The same directory under the spelling that every other way to write its
/// path leads to. The handle keeps its names in place on Windows, and the
/// identity shows that the new path leads to the same directory.
fn respelled(place: &Place, handles: &mut DirectoryHandles) -> io::Result<Place> {
    let mut path = std::fs::canonicalize(&place.path)?;
    if cfg!(windows)
        && let Some(plain) = path.to_str().and_then(|path| path.strip_prefix(r"\\?\"))
    {
        path = plain.into();
    }
    let again = Place {
        dir: handles.open(&path)?,
        path,
    };
    if again.dir.identity()? != place.dir.identity()? {
        return Err(io::Error::other("the folder changed while it was opened"));
    }
    Ok(again)
}

/// Whether the text means one place, and the same place to every program.
fn is_plain(path: &Path) -> bool {
    path.is_absolute()
        && path.to_str().is_some()
        && path.components().all(|part| match part {
            Component::Prefix(prefix) => matches!(prefix.kind(), std::path::Prefix::Disk(_)),
            Component::RootDir => true,
            Component::Normal(name) => {
                !cfg!(windows) || name.to_str().is_some_and(is_plain_windows_name)
            }
            Component::CurDir | Component::ParentDir => false,
        })
}

/// Windows drops trailing dots and spaces, and it opens a device for some
/// names, whatever extension follows.
fn is_plain_windows_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let numbered = |device: &str| {
        stem.get(..3)
            .is_some_and(|start| start.eq_ignore_ascii_case(device))
            && stem.chars().count() == 4
            && stem.ends_with(|last: char| last.is_ascii_digit() || "¹²³".contains(last))
    };
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device));
    !device
        && !numbered("COM")
        && !numbered("LPT")
        && !name.ends_with(['.', ' '])
        && !name.contains([':', '"', '<', '>', '|', '?', '*'])
}

pub(super) fn unavailable(path: &Path, error: &io::Error) -> SkillRefusal {
    refused(
        "skill_folder_unavailable",
        format!("{} cannot be opened: {error}", shown(path)),
    )
}

#[cfg(test)]
#[test]
fn windows_names_with_a_second_meaning_are_refused() {
    for name in [
        "skills.", "skills ", "con", "NUL.txt", "Com1", "lpt9.x", "a:b",
    ] {
        assert!(!is_plain_windows_name(name), "{name}");
    }
    for name in [".claude", "console", "com", "com10", "Ada Lovelace", "ünï"] {
        assert!(is_plain_windows_name(name), "{name}");
    }
    assert!(!is_plain(Path::new("skills")));
    #[cfg(windows)]
    for path in [
        r"\\server\share\skills",
        r"\\?\C:\skills",
        r"C:skills",
        r"C:\a\..\b",
    ] {
        assert!(!is_plain(Path::new(path)), "{path}");
    }
}

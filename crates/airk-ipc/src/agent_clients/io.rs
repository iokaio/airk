// SPDX-License-Identifier: Apache-2.0
//! The file layer: reads and edits as the invoking user, and the list of the
//! user-level files. Linked files and folders are refused, never followed.
use super::locations::UserLocations;
use super::writer::{EditFailure, Place, Start, open_folder};
use super::{Agent, Blocker};
use airk_process::directory::EntryKind;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Configuration files above this are refused.
pub(super) const MAX_BYTES: usize = 1_048_576;
const MAX_USER_FILES: usize = 64;
const MAX_DIRECTORY_ENTRIES: usize = 256;
const MAX_PROFILES: usize = 32;

#[cfg(any(test, feature = "test-support"))]
type BeforePublishObserver = Box<dyn FnOnce(&Path)>;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static BEFORE_PUBLISH_OBSERVER: std::cell::RefCell<Option<BeforePublishObserver>> = const { std::cell::RefCell::new(None) };
}

/// Test-local interleaving after staging, without changing release execution.
/// Visible only within the owning config module and its external test module.
#[cfg(any(test, feature = "test-support"))]
pub fn with_before_publish<T>(
    observer: impl FnOnce(&Path) + 'static,
    run: impl FnOnce() -> T,
) -> T {
    struct Reset(Option<BeforePublishObserver>);
    impl Drop for Reset {
        fn drop(&mut self) {
            BEFORE_PUBLISH_OBSERVER.with(|slot| {
                let _ = slot.replace(self.0.take());
            });
        }
    }
    let previous = BEFORE_PUBLISH_OBSERVER.with(|slot| slot.replace(Some(Box::new(observer))));
    let _reset = Reset(previous);
    run()
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn observe_before_publish(path: &Path) {
    let observer = BEFORE_PUBLISH_OBSERVER.with(|slot| slot.borrow_mut().take());
    if let Some(observer) = observer {
        observer(path);
    }
}

fn absent(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// The observer for `Observations::path_exists`: `Some(false)` only when the
/// path is observed absent; other errors are unknown.
pub fn path_exists(path: &str) -> Option<bool> {
    match fs::metadata(path) {
        Ok(_) => Some(true),
        Err(error) if absent(&error) => Some(false),
        Err(_) => None,
    }
}

/// The text of a settings file; `None` when the file or its folder is absent.
/// The error is a reason without the path and without any text of the file.
pub(super) fn read(path: &Path) -> Result<Option<String>, String> {
    Place::find(path, None)
        .and_then(|place| place.map_or(Ok(None), |place| place.read()))
        .map_err(|error| error.to_string())
}

/// [`read`], with the path in the error.
pub fn read_config(path: &Path) -> Result<Option<String>, String> {
    read(path).map_err(|reason| format!("{}: {reason}", path.display()))
}

/// Whether the folder of this file exists.
pub(super) fn has_folder(path: &Path) -> Result<bool, String> {
    Place::find(path, None)
        .map(|place| place.is_some())
        .map_err(|error| error.to_string())
}

fn found(path: &Path, create_below: Option<&Path>) -> Result<Option<Place>, EditFailure> {
    Place::find(path, create_below)
        .map_err(|error| format!("AIRK did not change {}: {error}", path.display()).into())
}

/// Refuse while a file of another change stands beside this one. What is wrong
/// with the path itself is the answer of [`read`].
pub(super) fn require_no_other_change(path: &Path) -> Result<(), EditFailure> {
    match Place::find(path, None) {
        Ok(Some(place)) => place.require_no_other_change(),
        _ => Ok(()),
    }
}

/// Whether an edit of this file could work. Writes nothing.
pub fn preflight_edit(path: &Path) -> Result<(), EditFailure> {
    let Some(place) = found(path, None)? else {
        return Ok(());
    };
    place.require_no_other_change()?;
    place.require_replaceable()
}

/// Edit as the invoking user and say whether the file changed. `edit` gets the
/// present text, or `None` for an absent file, and answers with the complete
/// new text. With `create`, missing folders inside `project_root` are made.
pub fn edit_file(
    path: &Path,
    project_root: Option<&Path>,
    create: bool,
    edit: impl FnOnce(Option<&str>) -> Result<String, String>,
) -> Result<bool, EditFailure> {
    edit_file_while(path, project_root, create, &|| true, edit)
}

pub(super) fn edit_file_while(
    path: &Path,
    project_root: Option<&Path>,
    create: bool,
    allowed: &dyn Fn() -> bool,
    edit: impl FnOnce(Option<&str>) -> Result<String, String>,
) -> Result<bool, EditFailure> {
    if !allowed() {
        return Err("The sign-in ended before the change.".into());
    }
    if project_root.is_some_and(|root| !path.starts_with(root)) {
        return Err(format!("{} is outside the project.", path.display()).into());
    }
    let Some(place) = found(path, project_root.filter(|_| create))? else {
        return Err(format!(
            "The folder of {} does not exist; AIRK creates folders only for project files.",
            path.display()
        )
        .into());
    };
    let start = place.start()?;
    let before = match &start {
        Start::Existing(existing) => Some(existing.text()),
        Start::Absent(_) => None,
    };
    let after = edit(before)?;
    if before == Some(after.as_str()) {
        return Ok(false);
    }
    if after.len() > MAX_BYTES {
        return Err("Updated configuration would exceed 1 MiB.".into());
    }
    match start {
        Start::Existing(existing) => existing.replace(&after, allowed)?,
        Start::Absent(place) => place.create(&after, allowed)?,
    }
    Ok(true)
}

fn blocker(code: &str, path: &Path) -> Blocker {
    Blocker {
        code: code.to_string(),
        file: Some(path.display().to_string()),
    }
}

/// Folder entries (name, real folder) and whether the bound cut the listing.
type Listing = (Vec<(String, bool)>, bool);

/// Entries of a real folder, at most `MAX_DIRECTORY_ENTRIES`: name and
/// whether it is a real (unlinked) folder. `None` when absent.
fn entries(folder: &Path) -> Result<Option<Listing>, String> {
    let Some(folder) = open_folder(folder, None).map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    let (names, over) = folder
        .entry_names_prefix(MAX_DIRECTORY_ENTRIES)
        .map_err(|error| error.to_string())?;
    let mut entries = names
        .into_iter()
        .map(|name| {
            let kind = folder.entry_kind(&name)?;
            Ok((
                name.to_string_lossy().into_owned(),
                kind == EntryKind::Directory,
            ))
        })
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    entries.sort();
    Ok(Some((entries, over)))
}

/// Add the VS Code profile files (`<User>/profiles/<name>/mcp.json`) and
/// Codex named profiles (`*.config.toml` beside `config.toml`) to the base
/// user locations (globalAgentInventory.ts), within its bounds.
pub fn expand_user_files(locations: &UserLocations) -> (Vec<(Agent, PathBuf)>, Vec<Blocker>) {
    let mut files: Vec<(Agent, PathBuf)> = locations
        .files
        .iter()
        .map(|(agent, path)| (*agent, PathBuf::from(path)))
        .collect();
    let mut blockers: Vec<Blocker> = locations
        .blockers
        .iter()
        .map(|code| Blocker {
            code: code.clone(),
            file: None,
        })
        .collect();
    for root in &locations.vscode_roots {
        let profiles = Path::new(root).join("profiles");
        match entries(&profiles) {
            Ok(None) => {}
            Ok(Some((items, over))) => {
                if over || items.len() > MAX_PROFILES {
                    blockers.push(blocker("vscode_profile_count_bound", &profiles));
                }
                for (name, folder) in items.into_iter().take(MAX_PROFILES) {
                    if folder {
                        files.push((Agent::Copilot, profiles.join(name).join("mcp.json")));
                    } else {
                        blockers.push(blocker(
                            "unsupported_vscode_profile_entry",
                            &profiles.join(name),
                        ));
                    }
                }
            }
            Err(_) => blockers.push(blocker(
                "vscode_profiles_unreadable_or_redirected",
                &profiles,
            )),
        }
    }
    let codex: Vec<PathBuf> = locations
        .files
        .iter()
        .filter(|(agent, _)| *agent == Agent::Codex)
        .filter_map(|(_, path)| Path::new(path).parent().map(Path::to_path_buf))
        .collect();
    for folder in codex {
        match entries(&folder) {
            Ok(None) => {}
            Ok(Some((items, over))) => {
                if over {
                    blockers.push(blocker("codex_directory_entry_bound", &folder));
                }
                let profiles: Vec<String> = items
                    .into_iter()
                    .filter(|(name, _)| name.ends_with(".config.toml"))
                    .map(|(name, _)| name)
                    .collect();
                if profiles.len() > MAX_PROFILES {
                    blockers.push(blocker("codex_profile_count_bound", &folder));
                }
                files.extend(
                    profiles
                        .into_iter()
                        .take(MAX_PROFILES)
                        .map(|name| (Agent::Codex, folder.join(name))),
                );
            }
            Err(_) => blockers.push(blocker("codex_profiles_unreadable_or_redirected", &folder)),
        }
    }
    let mut seen = Vec::new();
    files.retain(|(_, path)| {
        let fresh = !seen.contains(path);
        if fresh {
            seen.push(path.clone());
        }
        fresh
    });
    if files.len() > MAX_USER_FILES {
        files.truncate(MAX_USER_FILES);
        blockers.push(Blocker {
            code: "configuration_file_count_bound".into(),
            file: None,
        });
    }
    (files, blockers)
}

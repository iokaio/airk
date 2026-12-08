// SPDX-License-Identifier: Apache-2.0
//! `locate_folder`: from any absolute path to the index whose source folder
//! contains it (`docs/history/campaigns/arbiter/back-to-rust.md` Phase 2 step 2.1). Pure: the
//! service supplies the indexes' canonical source folders and, for a Git
//! worktree, the text of the worktree's `.git` file. "Not indexed" is an
//! ordinary answer. Contract: `CONTRACT.md` decision A6.

/// An index and one spelling of a source folder it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexRoot {
    pub index: String,
    pub root: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    pub index: String,
    pub root: String,
    /// The path relative to the index root, slash-separated; empty for the root itself.
    pub relative: String,
}

/// Normalize separators to `/`, drop a trailing separator, and fold case when the platform's
/// paths are case-insensitive.
pub fn normalize(path: &str, case_insensitive: bool) -> String {
    let mut text = path.replace('\\', "/");
    // Windows' verbatim prefix (`\\?\C:\...`, `\\?\UNC\server\...`) names the same folder.
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        text = format!("//{rest}");
    } else if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_owned();
    }
    while text.len() > 1 && text.ends_with('/') && !text.ends_with(":/") {
        text.pop();
    }
    if case_insensitive {
        text.to_lowercase()
    } else {
        text
    }
}

/// Compare path spellings using the caller's filesystem case policy.
pub fn same_path(left: &str, right: &str, case_insensitive: bool) -> bool {
    left == right || normalize(left, case_insensitive) == normalize(right, case_insensitive)
}

/// A containment probe for a known owner. Use `bind_folder` to preserve selection refusals.
pub fn locate(roots: &[IndexRoot], path: &str, case_insensitive: bool) -> Option<Located> {
    locate_checked(roots, path, case_insensitive).ok().flatten()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocateRefusal {
    Ambiguous,
}

impl LocateRefusal {
    pub fn code(self) -> super::tools::AgentToolErrorCode {
        match self {
            Self::Ambiguous => super::tools::AgentToolErrorCode::OriginatingIndexRequired,
        }
    }
}

impl std::fmt::Display for LocateRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code().as_str())
    }
}

impl std::error::Error for LocateRefusal {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderBinding {
    pub folder: Located,
    pub working_root: String,
}

/// Bind the working folder or its main checkout, preserving a refusal from either lookup.
/// The fallback returns the worktree root and main checkout, in that order.
pub fn bind_folder(
    roots: &[IndexRoot],
    folder: &str,
    case_insensitive: bool,
    worktree: impl FnOnce() -> Option<(String, String)>,
) -> Result<Option<FolderBinding>, LocateRefusal> {
    if let Some(folder) = locate_checked(roots, folder, case_insensitive)? {
        let working_root = folder.root.clone();
        return Ok(Some(FolderBinding {
            folder,
            working_root,
        }));
    }
    let Some((working_root, main)) = worktree() else {
        return Ok(None);
    };
    Ok(
        locate_checked(roots, &main, case_insensitive)?.map(|folder| FolderBinding {
            folder,
            working_root,
        }),
    )
}

/// Match whole path components, then choose the deepest source. Two spellings
/// of the same index at that depth keep the first match. Distinct ids require selection.
pub fn locate_checked(
    roots: &[IndexRoot],
    path: &str,
    case_insensitive: bool,
) -> Result<Option<Located>, LocateRefusal> {
    let wanted = normalize(path, case_insensitive);
    let original = normalize(path, false);
    let mut deepest = None;
    let mut ambiguous = false;
    for (length, candidate, relative) in roots.iter().filter_map(|candidate| {
        let root = normalize(&candidate.root, case_insensitive);
        let rest = if wanted == root {
            Some("")
        } else {
            wanted.strip_prefix(&root).and_then(|rest| {
                rest.strip_prefix('/')
                    .or(root.ends_with('/').then_some(rest))
            })
        }?;
        let segments = if rest.is_empty() {
            0
        } else {
            rest.split('/').count()
        };
        // Case folding can change a component's byte length. Keep the
        // original spelling and derive the relative suffix by components.
        let relative = if segments == 0 {
            ""
        } else {
            original
                .rsplitn(segments + 1, '/')
                .nth(segments)
                .map_or(original.as_str(), |prefix| &original[prefix.len() + 1..])
        };
        Some((
            root.split('/').filter(|part| !part.is_empty()).count(),
            candidate,
            relative,
        ))
    }) {
        match deepest {
            None => deepest = Some((length, candidate, relative)),
            Some((best, _, _)) if length > best => {
                deepest = Some((length, candidate, relative));
                ambiguous = false;
            }
            Some((best, first, _)) if length == best && first.index != candidate.index => {
                ambiguous = true;
            }
            _ => {}
        }
    }
    if ambiguous {
        return Err(LocateRefusal::Ambiguous);
    }
    Ok(deepest.map(|(_, candidate, relative)| Located {
        index: candidate.index.clone(),
        root: candidate.root.clone(),
        relative: relative.into(),
    }))
}

/// For a Git worktree, the main checkout's folder, from the worktree's `.git` file
/// (`gitdir: <main>/.git/worktrees/<name>`). `None` for anything else.
pub fn main_checkout(git_file: &str) -> Option<String> {
    let line = git_file.lines().next()?.trim();
    let gitdir = line.strip_prefix("gitdir:")?.trim().replace('\\', "/");
    let (git_folder, _) = gitdir.rsplit_once("/worktrees/")?;
    let main = git_folder.strip_suffix("/.git")?;
    (!main.is_empty()).then(|| main.to_owned())
}

/// Whether a path is under one of the user's silent folders (where AIRK adds nothing).
pub fn silenced(silent: &[String], path: &str, case_insensitive: bool) -> bool {
    let roots: Vec<IndexRoot> = silent
        .iter()
        .map(|root| IndexRoot {
            index: String::new(),
            root: root.clone(),
        })
        .collect();
    locate(&roots, path, case_insensitive).is_some()
}

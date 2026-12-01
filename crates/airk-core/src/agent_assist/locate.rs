// SPDX-License-Identifier: Apache-2.0
//! `locate_folder`: from any absolute path to the index whose source folder
//! contains it (`docs/arbiter/back-to-rust.md` Phase 2 step 2.1). Pure: the
//! service supplies the indexes' canonical source folders and, for a Git
//! worktree, the text of the worktree's `.git` file. "Not indexed" is an
//! ordinary answer. Contract: `CONTRACT.md` decision A6.

/// An index and the canonical source folder it reads.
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

/// The index whose root contains `path`, the longest root winning. A root contains a path when the
/// path equals it or continues it after a separator, so `C:/a/b` never contains `C:/a/bc`.
pub fn locate(roots: &[IndexRoot], path: &str, case_insensitive: bool) -> Option<Located> {
    let wanted = normalize(path, case_insensitive);
    let original = normalize(path, false);
    roots
        .iter()
        .filter_map(|candidate| {
            let root = normalize(&candidate.root, case_insensitive);
            let rest = if wanted == root {
                Some("")
            } else {
                wanted.strip_prefix(&root).and_then(|rest| {
                    rest.strip_prefix('/')
                        .or(root.ends_with('/').then_some(rest))
                })
            }?;
            Some((
                root.len(),
                candidate,
                original[original.len() - rest.len()..].to_owned(),
            ))
        })
        .max_by_key(|(length, _, _)| *length)
        .map(|(_, candidate, relative)| Located {
            index: candidate.index.clone(),
            root: candidate.root.clone(),
            relative,
        })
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

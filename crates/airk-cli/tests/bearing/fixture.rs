// SPDX-License-Identifier: Apache-2.0
mod history;

use super::format::{ObservedRange, Repository, Source, Synthetic};
use airk_core::agent_assist::hook::{Observation, line_sha256};
use anyhow::{Context, Result};
use std::{
    collections::BTreeMap,
    env, fs,
    path::Path,
    process::{Command, Output},
};

// Same maintained fictional tree as covering_hook_replays_read_search_and_edit_without_resupplying_known_facts.
macro_rules! cover_ranking {
    ($($path:literal),+ $(,)?) => {
        &[$(($path, include_bytes!(concat!(
            "../../../../scripts/arbiter-answer-eval/fixtures/cover-ranking/tree/",
            $path
        )).as_slice())),+]
    };
}

const COVER_RANKING: &[(&str, &[u8])] = cover_ranking![
    "src/Notebook/PageCursor.cs",
    "src/Notebook/Notebook.csproj",
    "tests/Notebook.Tests/BookmarkTests.cs",
    "tests/Notebook.Tests/MarginTests.cs",
    "tests/Notebook.Tests/Notebook.Tests.csproj",
];
const MAX_BLOB_BYTES: usize = 2 * 1024 * 1024;
const MAX_TREE_BYTES: usize = 8 * 1024 * 1024;

pub(super) struct Tree(BTreeMap<String, Vec<u8>>);

impl Tree {
    pub fn load(
        source: &Source,
        repository_root: Option<&Path>,
        fixture: &Path,
    ) -> Result<Option<Self>> {
        match source {
            Source::Synthetic {
                fixture: Synthetic::CoverRanking,
            } => Ok(Some(Self(
                COVER_RANKING
                    .iter()
                    .map(|(name, bytes)| ((*name).into(), bytes.to_vec()))
                    .collect(),
            ))),
            Source::External {
                repository,
                commit,
                files,
                composed,
            } => Ok(repository_path(repository_root, *repository)
                .and_then(|repository| Self::pinned(&repository, commit, files))
                .map(|mut tree| {
                    for (path, text) in composed {
                        tree.0.insert(path.clone(), text.as_bytes().to_vec());
                    }
                    tree
                })),
            Source::ExternalHistory {
                repository,
                commit,
                files,
                history,
            } => {
                let Some(repository) = repository_path(repository_root, *repository) else {
                    return Ok(None);
                };
                history::materialize(&repository, fixture, commit, history)?;
                Self::pinned(fixture, commit, files)
                    .context("could not read declared blobs at the pinned history commit")
                    .map(Some)
            }
        }
    }

    fn pinned(repository: &Path, commit: &str, files: &[String]) -> Option<Self> {
        if !git(repository, &["rev-parse", "--show-prefix"])?
            .stdout
            .trim_ascii()
            .is_empty()
            || git(repository, &["cat-file", "-t", commit])?
                .stdout
                .trim_ascii()
                != b"commit"
        {
            return None;
        }
        let mut tree = BTreeMap::new();
        let mut total = 0;
        for path in files {
            let spec = format!("{commit}:{path}");
            if git(repository, &["cat-file", "-t", &spec])?
                .stdout
                .trim_ascii()
                != b"blob"
            {
                return None;
            }
            let size = git(repository, &["cat-file", "-s", &spec])?.stdout;
            let size: usize = std::str::from_utf8(size.trim_ascii()).ok()?.parse().ok()?;
            if size > MAX_BLOB_BYTES || total + size > MAX_TREE_BYTES {
                return None;
            }
            let bytes = git(
                repository,
                &["show", "--no-textconv", "--no-ext-diff", &spec],
            )?
            .stdout;
            if bytes.len() != size {
                return None;
            }
            total += size;
            tree.insert(path.clone(), bytes);
        }
        Some(Self(tree))
    }

    pub fn write(&self, root: &Path) -> Result<()> {
        for (name, bytes) in &self.0 {
            let path = root.join(name);
            fs::create_dir_all(path.parent().context("missing fixture parent")?)?;
            fs::write(path, bytes)?;
        }
        Ok(())
    }

    pub fn observation(&self, range: &ObservedRange) -> Option<Observation> {
        let text = std::str::from_utf8(self.0.get(&range.path)?).ok()?;
        let count = (range.last_line - range.first_line + 1) as usize;
        let line_sha256: Vec<_> = text
            .lines()
            .skip((range.first_line - 1) as usize)
            .take(count)
            .map(line_sha256)
            .collect();
        (line_sha256.len() == count).then(|| Observation {
            path: range.path.clone(),
            first_line: Some(range.first_line),
            last_line: Some(range.last_line),
            line_sha256,
        })
    }
}

fn repository_path(root: Option<&Path>, repository: Repository) -> Option<std::path::PathBuf> {
    let root = root?.canonicalize().ok()?;
    let path = root
        .join(match repository {
            Repository::Munarium => "munarium",
            Repository::AskTheFiles => "askthefiles",
            Repository::ServiceWire => "ServiceWire",
        })
        .canonicalize()
        .ok()?;
    (path.parent()? == root).then_some(path)
}

/// Keep Git and the replay's state under the directory holding the test executable.
pub(super) fn directory() -> Result<tempfile::TempDir> {
    let exe = env::current_exe()?;
    let target = exe.parent().context("missing replay test directory")?;
    Ok(tempfile::Builder::new()
        .prefix("bearing-")
        .tempdir_in(target)?)
}

fn git(repository: &Path, args: &[&str]) -> Option<Output> {
    let output = git_command(repository).args(args).output().ok()?;
    output.status.success().then_some(output)
}

fn git_command(repository: &Path) -> Command {
    let mut command = Command::new("git");
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            command.env_remove(key);
        }
    }
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    command
        .args(["--no-pager", "--no-replace-objects", "-C"])
        .arg(repository)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null)
        .env("GIT_GRAFT_FILE", null)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0");
    command
}

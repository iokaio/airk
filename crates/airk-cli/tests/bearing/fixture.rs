// SPDX-License-Identifier: Apache-2.0
use super::format::{ObservedRange, Repository, Source, Synthetic};
use airk_core::agent_assist::hook::{Observation, line_sha256};
use anyhow::{Context, Result};
use std::{
    collections::BTreeMap,
    fs,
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
    pub fn load(source: &Source, repository_root: Option<&Path>) -> Option<Self> {
        match source {
            Source::Synthetic {
                fixture: Synthetic::CoverRanking,
            } => Some(Self(
                COVER_RANKING
                    .iter()
                    .map(|(name, bytes)| ((*name).into(), bytes.to_vec()))
                    .collect(),
            )),
            Source::External {
                repository,
                commit,
                files,
            } => Self::pinned(repository_root?, *repository, commit, files),
        }
    }

    fn pinned(root: &Path, repository: Repository, commit: &str, files: &[String]) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        let repository = root
            .join(match repository {
                Repository::Munarium => "munarium",
                Repository::AskTheFiles => "askthefiles",
                Repository::ServiceWire => "ServiceWire",
            })
            .canonicalize()
            .ok()?;
        if repository.parent()? != root
            || !git(&repository, &["rev-parse", "--show-prefix"])?
                .stdout
                .trim_ascii()
                .is_empty()
            || git(&repository, &["cat-file", "-t", commit])?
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
            if git(&repository, &["cat-file", "-t", &spec])?
                .stdout
                .trim_ascii()
                != b"blob"
            {
                return None;
            }
            let size = git(&repository, &["cat-file", "-s", &spec])?.stdout;
            let size: usize = std::str::from_utf8(size.trim_ascii()).ok()?.parse().ok()?;
            if size > MAX_BLOB_BYTES || total + size > MAX_TREE_BYTES {
                return None;
            }
            let bytes = git(
                &repository,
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

fn git(repository: &Path, args: &[&str]) -> Option<Output> {
    let output = Command::new("git")
        .args(["--no-pager", "--no-replace-objects", "-C"])
        .arg(repository)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .ok()?;
    output.status.success().then_some(output)
}

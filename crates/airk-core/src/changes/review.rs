// SPDX-License-Identifier: Apache-2.0
//! Bounded, inert change inputs for Workbench review.

mod diff;

use anyhow::{Context, Result, ensure};
use regex::{Regex, RegexBuilder};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const OPERATION: &str = "review_changes";
pub const RESULT_SCHEMA: &str = "airk.workbench.review/1";
pub const PATTERN_MAX_BYTES: usize = 512;
pub const DEFAULT_TEST_PATTERN: &str =
    r"(^|/)(tests?|__tests__|specs?)/|[._-](test|spec)\.[A-Za-z0-9]+$";
const MAX_INPUT_BYTES: usize = 48 * 1024;
const MAX_PATHS: usize = 1024;
const PAGE_SIZE: usize = 16;

pub fn test_pattern(text: &str) -> Result<Regex> {
    ensure!(
        !text.is_empty() && text.len() <= PATTERN_MAX_BYTES && !text.chars().any(char::is_control),
        "invalid test path pattern length or control character"
    );
    RegexBuilder::new(text)
        .size_limit(256 * 1024)
        .dfa_size_limit(256 * 1024)
        .build()
        .context("invalid test path pattern")
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    #[default]
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChangedFile {
    pub path: String,
    pub change: ChangeKind,
    pub original_path: Option<String>,
    #[serde(default)]
    pub staged: bool,
    #[serde(default)]
    pub unstaged: bool,
    #[serde(default)]
    pub dirty: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Changes,
    Impact,
    Tests,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "format", rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    Paths {
        text: String,
        #[serde(default)]
        change: ChangeKind,
    },
    Diff {
        text: String,
    },
    EditorGit {
        files: Vec<ChangedFile>,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub input: Input,
    pub view: View,
    #[serde(default)]
    pub offset: usize,
}

#[derive(Debug)]
pub struct Page {
    pub source: &'static str,
    pub view: View,
    pub files: Vec<ChangedFile>,
    pub offset: usize,
    pub total: usize,
    pub next_offset: Option<usize>,
}

impl Request {
    pub fn page(self) -> Result<Page> {
        let (source, files) = match self.input {
            Input::Paths { text, change } => {
                ensure!(
                    text.len() <= MAX_INPUT_BYTES,
                    "review input exceeds its byte limit"
                );
                let files = text
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(|path| ChangedFile::manual(path.to_owned(), change, None));
                ("manual_paths", collect(files)?)
            }
            Input::Diff { text } => {
                ensure!(
                    text.len() <= MAX_INPUT_BYTES,
                    "review input exceeds its byte limit"
                );
                ("manual_diff", collect(diff::parse(&text)?.into_iter())?)
            }
            Input::EditorGit { files } => {
                crate::index_catalog::encoded_size(&files, MAX_INPUT_BYTES)?;
                ("editor_git", collect(files.into_iter())?)
            }
        };
        let total = files.len();
        ensure!(
            self.offset == 0 || self.offset < total,
            "review offset is outside the changed-file set"
        );
        let files: Vec<_> = files
            .into_values()
            .skip(self.offset)
            .take(PAGE_SIZE)
            .collect();
        let end = self.offset + files.len();
        Ok(Page {
            source,
            view: self.view,
            files,
            offset: self.offset,
            total,
            next_offset: (end < total).then_some(end),
        })
    }
}

impl ChangedFile {
    fn manual(path: String, change: ChangeKind, original_path: Option<String>) -> Self {
        Self {
            path,
            change,
            original_path,
            staged: false,
            unstaged: false,
            dirty: false,
        }
    }
}

fn validate_path(path: &str) -> Result<()> {
    super::validate_path(path, false)?;
    ensure!(
        path.trim() == path
            && !path.chars().any(char::is_control)
            && !path.split('/').any(str::is_empty),
        "review requires an exact relative indexed path"
    );
    Ok(())
}

fn collect(files: impl Iterator<Item = ChangedFile>) -> Result<BTreeMap<String, ChangedFile>> {
    let mut out = BTreeMap::new();
    for file in files {
        validate_path(&file.path)?;
        if let Some(original) = &file.original_path {
            validate_path(original)?;
            ensure!(
                original != &file.path && file.change == ChangeKind::Renamed,
                "invalid review rename"
            );
        }
        ensure!(out.len() < MAX_PATHS, "review input exceeds its path limit");
        let prior = out.insert(file.path.clone(), file);
        ensure!(prior.is_none(), "repeated changed path");
    }
    Ok(out)
}

#[cfg(test)]
mod tests;

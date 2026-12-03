// SPDX-License-Identifier: Apache-2.0
//! Read changed paths from complete Git unified sections without applying a patch.

use super::{ChangeKind, ChangedFile};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use std::sync::LazyLock;

static HUNK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^@@ -[0-9]+(?:,([0-9]+))? \+[0-9]+(?:,([0-9]+))? @@").expect("static hunk syntax")
});

#[derive(Default)]
struct Section<'a> {
    header: (&'a str, &'a str),
    markers: (Option<Option<&'a str>>, Option<Option<&'a str>>),
    rename: (Option<&'a str>, Option<&'a str>),
    remaining: (usize, usize),
}

fn marker<'a>(path: &'a str, prefix: &str) -> Result<Option<&'a str>> {
    if path == "/dev/null" {
        Ok(None)
    } else {
        Ok(Some(
            path.strip_prefix(prefix)
                .context("invalid diff path marker")?,
        ))
    }
}

impl<'a> Section<'a> {
    fn finish(self) -> Result<ChangedFile> {
        ensure!(self.remaining == (0, 0), "incomplete unified diff hunk");
        let (before, after) = match (self.markers, self.rename) {
            ((Some(old), Some(new)), (None, None)) => (old, new),
            ((Some(Some(old)), Some(Some(new))), (Some(from), Some(to)))
                if (old, new) == (from, to) =>
            {
                (Some(old), Some(new))
            }
            ((None, None), (Some(from), Some(to))) => (Some(from), Some(to)),
            _ => bail!("diff section requires a complete file or rename header"),
        };
        ensure!(
            before.is_none_or(|path| path == self.header.0)
                && after.is_none_or(|path| path == self.header.1),
            "diff section paths disagree"
        );
        let (path, kind, original) = match (before, after) {
            (Some(before), Some(after)) if before == after => (after, ChangeKind::Modified, None),
            (Some(before), Some(after)) => (after, ChangeKind::Renamed, Some(before.to_owned())),
            (None, Some(after)) => (after, ChangeKind::Added, None),
            (Some(before), None) => (before, ChangeKind::Deleted, None),
            (None, None) => bail!("diff section has no usable indexed path"),
        };
        Ok(ChangedFile::manual(path.to_owned(), kind, original))
    }

    fn line(&mut self, line: &'a str) -> Result<()> {
        if line == r"\ No newline at end of file" {
            return Ok(());
        }
        if self.remaining != (0, 0) {
            let (old, new) = match line.as_bytes().first() {
                Some(b' ') => (1, 1),
                Some(b'-') => (1, 0),
                Some(b'+') => (0, 1),
                _ => bail!("invalid unified diff hunk content"),
            };
            self.remaining.0 = self
                .remaining
                .0
                .checked_sub(old)
                .context("invalid old hunk count")?;
            self.remaining.1 = self
                .remaining
                .1
                .checked_sub(new)
                .context("invalid new hunk count")?;
        } else if let Some(path) = line.strip_prefix("--- ") {
            ensure!(self.markers.0.is_none(), "duplicate old diff path");
            self.markers.0 = Some(marker(path, "a/")?);
        } else if let Some(path) = line.strip_prefix("+++ ") {
            ensure!(
                self.markers.0.is_some() && self.markers.1.is_none(),
                "unexpected new diff path"
            );
            self.markers.1 = Some(marker(path, "b/")?);
        } else if let Some(path) = line.strip_prefix("rename from ") {
            ensure!(
                self.rename.0.replace(path).is_none(),
                "duplicate old rename path"
            );
        } else if let Some(path) = line.strip_prefix("rename to ") {
            ensure!(
                self.rename.1.replace(path).is_none(),
                "duplicate new rename path"
            );
        } else if line.starts_with("@@") {
            ensure!(
                self.markers.0.is_some() && self.markers.1.is_some(),
                "diff hunk has no file header"
            );
            let parts = HUNK.captures(line).context("malformed unified diff hunk")?;
            let count = |i| parts.get(i).map_or(Ok(1), |range| range.as_str().parse());
            self.remaining = (count(1)?, count(2)?);
        } else if !line.is_empty() {
            let known = [
                "index ",
                "new file mode ",
                "deleted file mode ",
                "old mode ",
                "new mode ",
                "similarity index ",
                "dissimilarity index ",
            ];
            ensure!(
                known.iter().any(|prefix| line.starts_with(prefix)),
                "unsupported unified diff line"
            );
        }
        Ok(())
    }
}

pub(super) fn parse(text: &str) -> Result<Vec<ChangedFile>> {
    let mut section: Option<Section<'_>> = None;
    let mut files = Vec::new();
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("diff --git a/") {
            if let Some(old) = section.take() {
                files.push(old.finish()?);
            }
            let (before, after) = heading
                .split_once(" b/")
                .context("malformed Git diff header")?;
            ensure!(
                !heading.contains('"') && !after.contains(" b/"),
                "ambiguous Git diff paths"
            );
            section = Some(Section {
                header: (before, after),
                ..Section::default()
            });
        } else if let Some(section) = &mut section {
            section.line(line)?;
        } else {
            ensure!(
                line.trim().is_empty(),
                "supply a Git unified diff or exact changed paths"
            );
        }
    }
    files.push(section.context("no Git diff section")?.finish()?);
    Ok(files)
}

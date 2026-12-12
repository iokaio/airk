// SPDX-License-Identifier: Apache-2.0
//! Bounded Claude Code Edit response coordinates. Source stays in the adapter.

use airk_core::{
    agent_assist::{
        hook::{
            HookClient, HookEventKind, MAX_OBSERVED_LINES, ToolKind,
            failure_link::{EditedRange, FailureLinkEvidence, MAX_EDIT_RANGES},
        },
        locate,
    },
    identity::Sha256Digest,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};

pub(super) fn capture(
    client: HookClient,
    event: &HookEventKind,
    input: &Value,
) -> Option<FailureLinkEvidence> {
    if client != HookClient::ClaudeCode || input.get("tool_name")?.as_str()? != "Edit" {
        return None;
    }
    let HookEventKind::PostToolUse {
        tool: ToolKind::Edit,
        paths,
    } = event
    else {
        return None;
    };
    let [path] = paths.as_slice() else {
        return None;
    };
    let response = input.get("tool_response")?;
    if !same_reported_path(path, response.get("filePath")?.as_str()?, input) {
        return None;
    }
    let patch = response.get("structuredPatch")?.as_array()?;
    if patch.len() > MAX_EDIT_RANGES {
        return None;
    }
    let mut ranges = Vec::<EditedRange>::new();
    let mut changed = 0;
    let mut next_hunk = 1;
    for hunk in patch {
        let start = u32::try_from(hunk.get("newStart")?.as_u64()?).ok()?;
        let old_lines = hunk.get("oldLines")?.as_u64()?;
        let new_lines = hunk.get("newLines")?.as_u64()?;
        if start < next_hunk
            || new_lines > MAX_OBSERVED_LINES as u64
            || old_lines > MAX_OBSERVED_LINES as u64
        {
            return None;
        }
        let mut line = start;
        let mut old = 0;
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for value in hunk.get("lines")?.as_array()? {
            let record = value.as_str()?.trim_end_matches('\r');
            let (prefix, text) = record.split_at_checked(1)?;
            if text.contains(['\r', '\n']) {
                return None;
            }
            match prefix {
                "+" => {
                    changed += 1;
                    if changed > MAX_OBSERVED_LINES {
                        return None;
                    }
                    added.push(text);
                }
                "-" => {
                    old += 1;
                    if old > old_lines {
                        return None;
                    }
                    removed.push(text);
                    continue;
                }
                " " => {
                    old += 1;
                    append_changed_ranges(path, &added, &removed, line, &mut ranges)?;
                    added.clear();
                    removed.clear();
                }
                "\\" if record == "\\ No newline at end of file" => continue,
                _ => return None,
            }
            line = line.checked_add(1)?;
        }
        append_changed_ranges(path, &added, &removed, line, &mut ranges)?;
        if old != old_lines
            || u64::from(line - start) != new_lines
            || ranges.len() > MAX_EDIT_RANGES
        {
            return None;
        }
        next_hunk = line;
    }
    (!ranges.is_empty()).then_some(FailureLinkEvidence::Edit { ranges })
}

fn same_reported_path(left: &str, right: &str, input: &Value) -> bool {
    if left == right {
        return true;
    }
    let absolute = |text: &str| {
        let path = Path::new(text);
        if path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        {
            return None;
        }
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            let cwd = Path::new(input.get("cwd")?.as_str()?);
            if !cwd.is_absolute()
                || path
                    .components()
                    .any(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
            {
                return None;
            }
            cwd.join(path)
        };
        Some(resolved.components().collect::<PathBuf>())
    };
    match (absolute(left), absolute(right)) {
        (Some(left), Some(right)) => left
            .to_str()
            .zip(right.to_str())
            .is_some_and(|(left, right)| locate::same_path(left, right, cfg!(windows))),
        _ => false,
    }
}

fn append_changed_ranges(
    path: &str,
    added: &[&str],
    removed: &[&str],
    end: u32,
    ranges: &mut Vec<EditedRange>,
) -> Option<()> {
    let start = end.checked_sub(u32::try_from(added.len()).ok()?)?;
    let mut line = start;
    // An identical line on both sides can be alignment rather than an edit.
    // Omit it, including when changes on either side place it within a block.
    let changed = |text: &&str| !removed.contains(text);
    for group in added.chunk_by(|left, right| changed(left) == changed(right)) {
        if changed(&group[0]) {
            if ranges.len() == MAX_EDIT_RANGES {
                return None;
            }
            ranges.push(EditedRange {
                path: path.to_owned(),
                first_line: line,
                line_sha256: group
                    .iter()
                    .map(|text| Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into()))
                    .collect(),
            });
        }
        line = line.checked_add(u32::try_from(group.len()).ok()?)?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn failure_link_omits_identical_lines_and_deletion_only_replacements() {
        let mut ranges = Vec::new();
        append_changed_ranges(
            "src/a.rs",
            &["same", "changed", "kept"],
            &["same", "old", "kept"],
            9,
            &mut ranges,
        )
        .unwrap();
        assert_eq!(ranges.len(), 1);
        assert_eq!((ranges[0].first_line, ranges[0].last_line()), (7, Some(7)));
        ranges.clear();
        append_changed_ranges("src/a.rs", &["same"], &["same", "removed"], 7, &mut ranges).unwrap();
        assert!(ranges.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn failure_link_accepts_equivalent_edit_path_forms() {
        let input = json!({"cwd": r"c:\fixture"});
        assert!(same_reported_path(
            "src/MODULE.RS",
            r"C:\Fixture\src\module.rs",
            &input
        ));
        assert!(!same_reported_path(
            "src/MODULE.RS",
            r"C:\Other\src\module.rs",
            &input
        ));
    }

    #[test]
    fn failure_link_edit_fingerprints_changed_lines_only() {
        let event = HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec!["src/lib.rs".into()],
        };
        let input = json!({
            "tool_name": "Edit",
            "tool_response": {
                "filePath": "src/lib.rs",
                "structuredPatch":[{"oldStart": 8, "oldLines": 4, "newStart": 8, "newLines": 5,
                    "lines":[" context", "-old", "+first", "+second", " more", " end"]}]
            }
        });
        let Some(FailureLinkEvidence::Edit { ranges }) =
            capture(HookClient::ClaudeCode, &event, &input)
        else {
            panic!("expected a range");
        };
        assert_eq!(ranges.len(), 1);
        assert_eq!((ranges[0].first_line, ranges[0].last_line()), (9, Some(10)));
        assert_eq!(
            ranges[0].line_sha256[0],
            Sha256Digest::from_bytes(Sha256::digest(b"first").into())
        );
        let mut malformed = input.clone();
        malformed["tool_response"]["structuredPatch"][0]["newLines"] = json!(6);
        assert!(capture(HookClient::ClaudeCode, &event, &malformed).is_none());
        assert!(capture(HookClient::Codex, &event, &input).is_none());
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Bounded Claude Code Edit response coordinates. Source stays in the adapter.

use airk_core::{
    agent_assist::hook::{
        HookClient, HookEventKind, MAX_OBSERVED_LINES, ToolKind,
        failure_link::{EditedRange, FailureLinkEvidence, MAX_EDIT_RANGES},
    },
    identity::Sha256Digest,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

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
    if response.get("filePath")?.as_str()? != path {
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
        if start < next_hunk || new_lines > MAX_OBSERVED_LINES as u64 {
            return None;
        }
        let mut line = start;
        let mut old = 0;
        let mut removed = Vec::new();
        let mut added = Vec::new();
        let flush =
            |added: &mut Vec<&str>, removed: &mut Vec<&str>, end, ranges: &mut Vec<EditedRange>| {
                if !added.is_empty() && added != removed {
                    ranges.push(EditedRange {
                        path: path.clone(),
                        first_line: u32::checked_sub(end, u32::try_from(added.len()).ok()?)?,
                        line_sha256: added
                            .iter()
                            .map(|text| {
                                Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into())
                            })
                            .collect(),
                    });
                }
                added.clear();
                removed.clear();
                Some(())
            };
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
                    removed.push(text);
                    continue;
                }
                " " => {
                    old += 1;
                    flush(&mut added, &mut removed, line, &mut ranges)?;
                }
                "\\" if record == "\\ No newline at end of file" => continue,
                _ => return None,
            }
            line = line.checked_add(1)?;
        }
        flush(&mut added, &mut removed, line, &mut ranges)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

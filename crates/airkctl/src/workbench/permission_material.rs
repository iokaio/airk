// SPDX-License-Identifier: Apache-2.0
//! Bounded, live vendor change material for one pending permission.
use airk_core::service_events::workbench_lifecycle::{
    WorkbenchChangeLabel as Label, WorkbenchChangeSection, WorkbenchProposedChange,
};
use serde_json::Value;

const MAX_BYTES: usize = 64 * 1024;

fn bounded<'a>(parts: impl IntoIterator<Item = (Label, &'a str)>) -> WorkbenchProposedChange {
    bounded_sections(parts.into_iter().map(|(label, text)| (label, text, None)))
}

fn bounded_sections<'a>(
    parts: impl IntoIterator<Item = (Label, &'a str, Option<u32>)>,
) -> WorkbenchProposedChange {
    let mut sections = Vec::new();
    let mut total = 0;
    let mut remaining = MAX_BYTES;
    for (label, text, file_index) in parts {
        total += text.len();
        if remaining == 0 {
            continue;
        }
        let end = text.floor_char_boundary(remaining.min(text.len()));
        sections.push(WorkbenchChangeSection {
            label,
            text: text[..end].into(),
            file_index,
        });
        // A partial UTF-8 scalar ends the prefix for the whole proposal.
        remaining = if end < text.len() { 0 } else { remaining - end };
    }
    WorkbenchProposedChange {
        shown_bytes: sections.iter().map(|part| part.text.len() as u32).sum(),
        total_bytes: total as u32,
        sections,
        files: None,
    }
}

pub(super) fn claude(action: &str, input: &Value) -> Option<WorkbenchProposedChange> {
    match action {
        "Edit" => Some(bounded([
            (Label::Before, input["old_string"].as_str()?),
            (Label::After, input["new_string"].as_str()?),
        ])),
        "Write" => Some(bounded([(Label::Content, input["content"].as_str()?)])),
        _ => None,
    }
}

pub(super) fn acp(path: &str, content: &Value) -> Option<WorkbenchProposedChange> {
    let mut matching = content
        .as_array()?
        .iter()
        .filter(|item| item["type"] == "diff" && item["path"] == path);
    let diff = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    acp_diff(diff)
}

pub(super) fn acp_diffs(content: &Value) -> impl Iterator<Item = (&str, WorkbenchProposedChange)> {
    content.as_array().into_iter().flatten().filter_map(|diff| {
        if diff["type"] != "diff" {
            return None;
        }
        Some((diff["path"].as_str()?, acp_diff(diff)?))
    })
}

fn acp_diff(diff: &Value) -> Option<WorkbenchProposedChange> {
    let after = diff["newText"].as_str()?;
    let review = if let Some(before) = diff["oldText"].as_str() {
        bounded([(Label::Before, before), (Label::After, after)])
    } else if diff["oldText"].is_null() {
        bounded([(Label::Content, after)])
    } else {
        return None;
    };
    Some(review)
}

pub(super) fn patch(diff: &str) -> WorkbenchProposedChange {
    bounded([(Label::Patch, diff)])
}

pub(super) fn file_patches<'a>(
    patches: impl IntoIterator<Item = (usize, &'a str)>,
) -> WorkbenchProposedChange {
    bounded_sections(
        patches
            .into_iter()
            .map(|(index, text)| (Label::Patch, text, Some(index as u32))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn permission_review_keeps_exact_vendor_text() {
        let before = "old\r\n  😀";
        let after = "\tnew\n";
        let expected = json!({
            "sections": [{"label":"before","text":before},{"label":"after","text":after}],
            "shown_bytes":before.len()+after.len(), "total_bytes":before.len()+after.len(),
        });
        assert_eq!(
            json!(claude(
                "Edit",
                &json!({
                    "file_path":"src/csv.rs","old_string":before,"new_string":after
                })
            )),
            expected
        );
        assert_eq!(
            json!(acp(
                "src/csv.rs",
                &json!([{
                    "type":"diff","path":"src/csv.rs","oldText":before,"newText":after,
                }])
            )),
            expected
        );
        assert!(
            acp(
                "another.rs",
                &json!([{
                    "type":"diff","path":"src/csv.rs","oldText":before,"newText":after,
                }])
            )
            .is_none()
        );
        assert!(claude("Edit", &json!({"old_string":before})).is_none());
        assert_eq!(
            json!(claude("Write", &json!({"content":""})))["sections"][0],
            json!({"label":"content","text":""})
        );
        assert_eq!(
            json!(patch("@@ -1 +1 @@\n-old\n+new\n"))["sections"][0],
            json!({"label":"patch","text":"@@ -1 +1 @@\n-old\n+new\n"})
        );
    }

    #[test]
    fn permission_change_text_stays_out_of_the_saved_decision() {
        let mut review = file_patches([(0, "+unique proposed source text")]);
        review.files = Some(Box::new(
            airk_core::service_events::workbench_lifecycle::WorkbenchChangeFiles {
                paths: vec!["private-path.py".into(), "missing.py".into()],
                refusal: Some("missing.py is missing.".into()),
            },
        ));
        let event = json!({
            "kind": "permission_request",
            "permission_id": "08080808080808080808080808080808",
            "action": "Edit file",
            "options": [{"choice_id":"deny","label":"Deny"},{"choice_id":"allow","label":"Allow once"}],
            "review": review,
        });
        let decision = super::super::recording::permission_decision(&event).unwrap();
        let saved = serde_json::to_value(decision).unwrap();
        assert!(saved.to_string().contains("Allow once"));
        assert!(!saved.to_string().contains("unique proposed source text"));
        assert!(!saved.to_string().contains("private-path.py"));
        assert!(!saved.to_string().contains("missing.py"));
        assert!(saved.get("review").is_none());
    }

    #[test]
    fn truncation_shares_one_budget_across_the_file_item() {
        let first = "a".repeat(MAX_BYTES - 5);
        let review = file_patches([(0, first.as_str()), (1, "ééé"), (2, "later")]);
        assert_eq!(review.shown_bytes as usize, MAX_BYTES - 1);
        assert_eq!(review.total_bytes as usize, MAX_BYTES + 6);
        assert_eq!(review.sections.len(), 2);
        assert_eq!(review.sections[0].text, first);
        assert_eq!(review.sections[1].file_index, Some(1));
        assert_eq!(review.sections[1].text, "éé");
    }

    #[test]
    fn truncation_keeps_a_utf8_prefix_and_reports_exact_byte_counts() {
        let before = format!("{}é", "a".repeat(MAX_BYTES - 1));
        let review = bounded([(Label::Before, &before[..]), (Label::After, "end")]);
        assert_eq!(review.shown_bytes as usize, MAX_BYTES - 1);
        assert_eq!(review.total_bytes as usize, MAX_BYTES + 4);
        assert_eq!(review.sections.len(), 1);
        assert_eq!(review.sections[0].text, before[..MAX_BYTES - 1]);
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Bounded, live vendor change material for one pending permission.
use airk_core::service_events::workbench_lifecycle::{
    WorkbenchChangeLabel as Label, WorkbenchChangeSection, WorkbenchProposedChange,
};
use serde_json::Value;

const MAX_BYTES: usize = 64 * 1024;

fn bounded<'a>(parts: impl IntoIterator<Item = (Label, &'a str)>) -> WorkbenchProposedChange {
    let mut sections = Vec::new();
    let mut total = 0;
    let mut remaining = MAX_BYTES;
    for (label, text) in parts {
        total += text.len();
        if remaining == 0 {
            continue;
        }
        let end = text.floor_char_boundary(remaining.min(text.len()));
        sections.push(WorkbenchChangeSection {
            label,
            text: text[..end].into(),
        });
        // A partial UTF-8 scalar ends the prefix for the whole proposal.
        remaining = if end < text.len() { 0 } else { remaining - end };
    }
    WorkbenchProposedChange {
        shown_bytes: sections.iter().map(|part| part.text.len() as u32).sum(),
        total_bytes: total as u32,
        sections,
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
    let mut diffs = content
        .as_array()?
        .iter()
        .filter(|item| item["type"] == "diff");
    let diff = diffs.next()?;
    if diffs.next().is_some() || diff["path"] != path {
        return None;
    }
    let after = diff["newText"].as_str()?;
    if let Some(before) = diff["oldText"].as_str() {
        Some(bounded([(Label::Before, before), (Label::After, after)]))
    } else if diff["oldText"].is_null() {
        Some(bounded([(Label::Content, after)]))
    } else {
        None
    }
}

pub(super) fn patch(diff: &str) -> WorkbenchProposedChange {
    bounded([(Label::Patch, diff)])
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
        let event = json!({
            "kind": "permission_request",
            "permission_id": "08080808080808080808080808080808",
            "action": "Edit file",
            "options": [{"choice_id":"deny","label":"Deny"},{"choice_id":"allow","label":"Allow once"}],
            "review": patch("+unique proposed source text"),
        });
        let decision = super::super::recording::permission_decision(&event).unwrap();
        let saved = serde_json::to_value(decision).unwrap();
        assert!(saved.to_string().contains("Allow once"));
        assert!(!saved.to_string().contains("unique proposed source text"));
        assert!(saved.get("review").is_none());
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

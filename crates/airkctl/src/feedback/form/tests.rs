// SPDX-License-Identifier: Apache-2.0

use super::*;

fn example(kind: Kind) -> Draft {
    Draft {
        title: "A public example".into(),
        kind,
        fields: kind
            .fields()
            .iter()
            .map(|(_, required)| {
                if *required {
                    "Example".into()
                } else {
                    String::new()
                }
            })
            .collect(),
        diagnostics: None,
    }
}

#[test]
fn feedback_model_enforces_one_tracker_and_encodes_the_exact_text() {
    let tracker = Tracker::release().unwrap();
    assert!(Tracker::admit(None).is_none());
    assert!(Tracker::admit(Some("")).is_none());
    assert!(Tracker::admit(Some("iokaio/airk")).is_none());
    assert_eq!(tracker.repository(), "github.com/iokaio/airk-feedback");
    let mut draft = example(Kind::Feedback);
    draft.title = "Café & tea".into();
    let review = Review::prepare(tracker, draft).ok().unwrap();
    let (_, expected) = review.checked_payload().unwrap();
    assert_eq!(
        expected,
        "Report type: Feedback\n\n## AIRK area\n\nExample\n\n## What worked or caused friction\n\nExample\n\n## Why\n\nExample\n"
    );
    let url = review.prefill().unwrap();
    assert!(url.starts_with("https://github.com/iokaio/airk-feedback/issues/new?title=Caf%C3%A9%20%26%20tea&body=Report%20type%3A%20Feedback%0A"));
    assert!(
        tracker
            .issue_link("https://github.com/iokaio/airk/issues/1")
            .is_none()
    );
    assert!(
        tracker
            .issue_link("https://github.com/iokaio/airk-feedback/issues/1?changed=true")
            .is_none()
    );
}

#[test]
fn feedback_model_redacts_each_field_and_diagnostic_with_the_1b_rules() {
    let tracker = Tracker::release().unwrap();
    for kind in [Kind::Bug, Kind::Feature, Kind::Feedback] {
        let mut draft = example(kind);
        draft.title = "token: ghp_ABCDEFGHIJKLMNOP".into();
        draft.fields.fill("-----BEGIN PRIVATE KEY-----".into());
        draft.diagnostics = Some(Diagnostics {
            version: "1.2.3",
            build: Some("ghp_ABCDEFGHIJKLMNOP".into()),
            platform: "windows x86_64".into(),
            client: "AIRK CLI",
        });
        let review = Review::prepare(tracker, draft).ok().unwrap();
        let (title, body) = review.checked_payload().unwrap();
        assert_eq!(title, "[Redacted title]");
        assert_eq!(review.redactions().len(), kind.fields().len() + 2);
        assert!(!body.contains("PRIVATE KEY"));
        assert!(!body.contains("ABCDEFGHIJKLMNOP"));
        assert!(body.contains("AIRK version: 1.2.3"));
    }
}

#[test]
fn feedback_model_invalidates_modified_payload_at_delivery() {
    let mut review = Review::prepare(Tracker::release().unwrap(), example(Kind::Feature))
        .ok()
        .unwrap();
    review.body.push_str("\napp_password=fixture-only");
    assert!(review.checked_payload().is_none());
    assert!(review.prefill().is_none());
}

#[test]
fn feedback_model_counts_utf8_before_scan_and_preserves_long_copy_text() {
    let tracker = Tracker::release().unwrap();
    let mut draft = example(Kind::Feedback);
    draft.title = "é".repeat(61);
    assert!(matches!(
        Review::prepare(tracker, draft),
        Err(PrepareError::Field("Issue title"))
    ));
    let mut draft = example(Kind::Feedback);
    draft.fields[2] = "é".repeat(1000);
    let review = Review::prepare(tracker, draft).ok().unwrap();
    assert!(review.prefill().is_none());
    assert!(
        review
            .checked_payload()
            .unwrap()
            .1
            .ends_with(&format!("{}\n", "é".repeat(1000)))
    );
}

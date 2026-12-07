// SPDX-License-Identifier: Apache-2.0
use super::*;

fn first() -> Incarnation {
    Incarnation::from_bytes([2; 16])
}
fn sample(title: &str) -> Review {
    let draft = airk_core::workbench_owner::WorkbenchFeedbackDraft {
        kind: airk_core::workbench_owner::WorkbenchFeedbackKind::Feedback,
        title: title.into(),
        fields: ["Workbench", "Preserves <sample> text.", "Café", ""]
            .map(String::from)
            .into(),
        include_diagnostics: false,
    };
    super::super::prepare_owner(draft, "AIRK browser")
        .ok()
        .unwrap()
}

#[test]
fn browser_feedback_invalidates_old_pending_expired_and_redacted_reviews() {
    let mut host = BrowserFeedback::default();
    let now = Instant::now();
    host.prepare(first(), sample("Report sample"), now);
    let old = host.current(first()).unwrap().clone();
    assert_eq!(
        host.request_review(first(), now + LIFETIME).err(),
        Some(STALE)
    );
    *old.stage.lock().unwrap() = Stage::Waiting;
    old.finish(Ok(Outcome::Missing));
    assert!(matches!(
        host.status(first(), now),
        Ok(Reply::FeedbackReviewPending { .. })
    ));
    host.invalidate().unwrap();
    assert!(!old.release(false));
    let next = Incarnation::from_bytes([3; 16]);
    host.prepare(next, sample("password: fixture-value"), now);
    assert_eq!(host.request_review(first(), now).err(), Some(STALE));
    assert_eq!(
        host.request_review(next, now).err(),
        Some("feedback_redacted")
    );
    assert!(host.job.is_none());
    let pending = host.current(next).unwrap().clone();
    host.close();
    assert!(!pending.release(false));
}

#[test]
fn browser_feedback_only_confirmed_missing_or_signed_out_can_offer_handoff() {
    for (outcome, permitted) in [
        (Outcome::Missing, true),
        (Outcome::SignedOut, true),
        (Outcome::Uncertain, false),
        (Outcome::AuthFailed, false),
    ] {
        let mut host = BrowserFeedback::default();
        let now = Instant::now();
        host.prepare(first(), sample("Report sample"), now);
        let entry = host.current(first()).unwrap();
        *entry.stage.lock().unwrap() = Stage::Waiting;
        let observed = entry.confirm_and_deliver("fixture", "submit fixture", |_| outcome);
        entry.finish(observed);
        let Ok(Reply::FeedbackReviewFinished { handoff, .. }) = host.status(first(), now) else {
            panic!("missing detached result")
        };
        assert_eq!(handoff.is_some(), permitted);
        if let Some(handoff) = handoff {
            assert_eq!(
                handoff.tracker_url,
                "https://github.com/iokaio/airk-feedback/issues/new"
            );
            assert_eq!(handoff.prefilled_url, entry.review.prefill());
        }
    }
}

#[test]
fn browser_feedback_shared_custody_requires_fresh_native_duplicate_confirmation() {
    use crate::cli::feedback::tests::FakeGh;
    let fake = FakeGh::new();
    let events = || std::fs::read_to_string(fake.path().join("events")).unwrap();
    let native = sample("Report sample");
    std::fs::write(fake.path().join("behavior"), "wrong-stream").unwrap();
    // A different native surface made the first dispatch and lost the result.
    assert_eq!(
        fake.submit(super::super::confirm_owner(&native, None).unwrap()),
        Outcome::Uncertain
    );
    assert_eq!(events().lines().collect::<Vec<_>>(), ["auth", "issue"]);
    let mut helper = BrowserFeedback::default();
    let now = Instant::now();
    helper.prepare(first(), sample("Report sample"), now);
    let entry = helper.current(first()).unwrap().clone();
    assert_eq!(
        entry.confirm_and_deliver("first", "submit first", |_| panic!()),
        Err(STALE)
    );
    *entry.stage.lock().unwrap() = Stage::Waiting;
    assert_eq!(
        entry.confirm_duplicate("fresh", "duplicate fresh", |_| panic!()),
        Err(STALE)
    );
    assert_eq!(
        entry.confirm_and_deliver("first", "submit first", |confirmed| fake.submit(confirmed)),
        Ok(Outcome::DuplicateRisk)
    );
    assert_eq!(
        entry.confirm_and_deliver("first", "submit first", |_| panic!()),
        Err(STALE)
    );
    assert_eq!(
        entry.confirm_duplicate("fresh", "submit first", |_| panic!()),
        Err("feedback_cancelled")
    );
    assert_eq!(
        entry.confirm_duplicate("fresh", "duplicate first", |_| panic!()),
        Err("feedback_cancelled")
    );
    assert_eq!(events().lines().collect::<Vec<_>>(), ["auth", "issue"]);
    std::fs::write(fake.path().join("behavior"), "posted").unwrap();
    let outcome = entry.confirm_duplicate("fresh", "duplicate fresh", |confirmed| {
        fake.submit(confirmed)
    });
    entry.finish(outcome);
    assert_eq!(
        entry.confirm_duplicate("fresh", "duplicate fresh", |_| panic!()),
        Err(STALE)
    );
    let reply = serde_json::to_value(helper.status(first(), now).unwrap()).unwrap();
    assert_eq!(reply["result"]["status"], "posted");
    assert_eq!(
        reply["result"]["issue_url"],
        "https://github.com/iokaio/airk-feedback/issues/17"
    );
    assert!(reply["handoff"].is_null());
    assert_eq!(
        std::fs::read_to_string(fake.path().join("issue.stdin")).unwrap(),
        entry.review.checked_payload().unwrap().1
    );
    assert_eq!(
        events().lines().collect::<Vec<_>>(),
        ["auth", "issue", "auth", "issue"]
    );
}

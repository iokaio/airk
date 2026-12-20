// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::location_tree::TreeRefused;
use serde_json::json;

fn stopped_by(value: Value) -> ControlResponse {
    match member_reply(value) {
        Ok(reply) => panic!("typed worker answer: {reply:?}"),
        Err(response) => *response,
    }
}
fn code(response: ControlResponse) -> String {
    match response {
        ControlResponse::Failure { code } => code,
        other => panic!("{}", serde_json::to_string(&other).unwrap()),
    }
}

#[test]
fn a_typed_worker_answer_keeps_its_page_or_refusal() {
    let page = json!({"state": "page", "value": {
        "revision": "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555",
        "rows": [], "total": {"kind": "at_least", "count": 3},
        "gaps": [{"reason": "time_budget"}], "continuation": null}});
    let typed = |value| member_reply(value).ok().expect("typed worker answer");
    let read = typed(page.clone());
    assert!(matches!(read, LocationTreeMemberReply::Page(_)));
    assert_eq!(serde_json::to_value(read).unwrap(), page);
    assert_eq!(
        typed(json!({"state": "refused", "value": "stale_continuation"})),
        LocationTreeMemberReply::Refused(TreeRefused::StaleContinuation)
    );
    // A changed worker shape is a fault, never an empty tree.
    let response = stopped_by(json!({"state": "page", "value": {"rows": []}}));
    assert!(matches!(response, ControlResponse::ToolCallFailed { .. }));
}

#[test]
fn a_setup_refusal_keeps_its_retry_and_hides_everything_else() {
    let busy = |error: Value| {
        [
            json!({"isError": true, "structuredContent": {"error": error}}),
            json!({"isError": true, "content": [
                {"type": "text", "text": json!({"error": error}).to_string()}]}),
        ]
    };
    let retryable = json!({"code": "index_worker_busy", "retryable": true, "retry_after_ms": 40});
    for envelope in busy(retryable) {
        let ControlResponse::Retry(retry) = stopped_by(envelope) else {
            panic!("retry expected")
        };
        assert_eq!(retry.code, "index_worker_busy");
        assert_eq!(retry.retry_after_ms.get(), 40);
    }
    let private = json!({"code": "private_setup_detail", "retryable": false});
    for envelope in busy(private).into_iter().chain([
        json!({}),
        json!({"content": [{"type": "text", "text": "not JSON"}]}),
    ]) {
        assert_eq!(code(stopped_by(envelope)), "scoped_read_unavailable");
    }
}

#[test]
fn only_a_refused_spelling_is_named_before_the_worker_starts() {
    for (refused, expected) in [
        (TreeRefused::ScopeNameUnknown, "scope_name_unknown"),
        (TreeRefused::SelectionEmpty, "selection_empty"),
        (TreeRefused::Limits, "invalid_arguments"),
    ] {
        assert_eq!(code(*tree_failure(refused.into())), expected);
    }
    let fault = tree_failure(anyhow::anyhow!("a fault of this service"));
    assert!(matches!(*fault, ControlResponse::ToolCallFailed { .. }));
}

/// Listing, opening the worker and every other step end at the narrowed
/// deadline, not at the caller's original one. A worker that is still being
/// opened when the tree's own limit passes ends the read before enumeration.
#[tokio::test]
async fn a_step_that_outlives_the_narrowed_deadline_ends_the_read() {
    let caller = ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(600),
        Default::default(),
    );
    let context = caller.narrowed(Instant::now() + Duration::from_millis(50));
    let opening = within(&context, std::future::pending::<Result<(), Stopped>>());
    let ended = tokio::time::timeout(Duration::from_secs(60), opening)
        .await
        .expect("the step ends at the narrowed deadline, long before the caller's");
    match ended {
        Err(response) => assert!(matches!(*response, ControlResponse::ToolCallFailed { .. })),
        Ok(()) => panic!("a pending step finished"),
    }
    // A step that finishes in time keeps its answer.
    assert_eq!(
        within(&context, async { Ok::<_, Stopped>(7) }).await.ok(),
        Some(7)
    );
}

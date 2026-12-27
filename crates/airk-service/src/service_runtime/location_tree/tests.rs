// SPDX-License-Identifier: Apache-2.0
use super::*;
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
        "gaps": [{"reason": "time_budget"}], "selected": true}});
    let typed = |value| match member_reply(value) {
        Ok(Ok(reply)) => reply,
        _ => panic!("typed worker answer expected"),
    };
    let read = typed(page.clone());
    assert!(matches!(read, LocationTreeMemberReply::Page(_)));
    assert_eq!(serde_json::to_value(read).unwrap(), page);
    let refused = json!({"state": "refused", "value": {
        "revision": page["value"]["revision"], "code": "repository_unresolved"}});
    let read = typed(refused.clone());
    assert!(matches!(
        read,
        LocationTreeMemberReply::Refused {
            code: TreeRefused::RepositoryUnresolved,
            ..
        }
    ));
    assert_eq!(serde_json::to_value(read).unwrap(), refused);
    assert_eq!(
        typed(json!({"state": "unpublished"})),
        LocationTreeMemberReply::Unpublished
    );
    // A changed worker shape is a fault, never an empty tree.
    let response = stopped_by(json!({"state": "page", "value": {"rows": []}}));
    assert!(matches!(response, ControlResponse::ToolCallFailed { .. }));
}

/// A worker that used up its starts is a folder that could not answer, and the
/// tree knows why.
#[test]
fn a_worker_that_cannot_start_is_a_silent_folder() {
    let exhausted = json!({"isError": true, "structuredContent": {"error": {
        "code": "worker_start_exhausted", "retryable": false}}});
    let Ok(Err(error)) = member_reply(exhausted) else {
        panic!("a silent folder expected")
    };
    assert!(matches!(
        error.downcast_ref(),
        Some(ConnectionSetupPending::RestartExhausted)
    ));
}

/// A folder whose last start gave no answer is silent too. Alone it keeps its
/// code, and its retry when the refusal can pass.
#[test]
fn a_folder_that_did_not_start_is_a_silent_folder() {
    for (retryable, wait) in [(false, None), (true, std::num::NonZeroU64::new(100))] {
        let mut error = json!({"code": "project_restart_backoff", "retryable": retryable});
        if retryable {
            error["retry_after_ms"] = json!(100);
        }
        let Ok(Err(error)) =
            member_reply(json!({"isError": true, "structuredContent": {"error": error}}))
        else {
            panic!("a silent folder expected")
        };
        let silence = *error.downcast_ref::<Silence>().unwrap();
        assert_eq!(silence, Silence::NotStarted(wait));
        let mut read = evidence_read::Evaluated::default();
        let folder = |byte| {
            airk_core::index_catalog::IndexId::from_identity(Incarnation::from_bytes([byte; 16]))
        };
        read.add(folder(1), Err(silence));
        let refusal = *from_evidence(&read.lone_start().unwrap());
        match wait {
            Some(wait) => assert!(matches!(refusal, ControlResponse::Retry(retry)
                if retry.code == "project_restart_backoff" && retry.retry_after_ms == wait)),
            None => assert_eq!(code(refusal), "project_restart_backoff"),
        }
        read.add(folder(2), Err(Silence::Lost));
        assert!(read.lone_start().is_none(), "several folders are gaps");
    }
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
    // A worker that found the storage busy has its retry in the body itself.
    let hint = json!({"status": "retry", "retryable": true, "code": "publication_busy",
        "retry_after_ms": 25, "action": "repeat_same_request"});
    for envelope in [
        hint.clone(),
        json!({"isError": true, "structuredContent": hint}),
        json!({"isError": true, "content": [{"type": "text", "text": hint.to_string()}]}),
    ] {
        let ControlResponse::Retry(retry) = stopped_by(envelope) else {
            panic!("retry expected")
        };
        assert_eq!(retry.code, "publication_busy");
        assert_eq!(retry.retry_after_ms.get(), 25);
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
fn a_refused_page_is_named_and_a_fault_of_this_service_is_not() {
    for (refused, expected) in [
        (TreeRefused::StaleContinuation, "stale_continuation"),
        (TreeRefused::SelectionEmpty, "selection_empty"),
        (TreeRefused::Limits, "invalid_arguments"),
    ] {
        assert_eq!(code(*tree_failure(refused.into())), expected);
    }
    let fault = tree_failure(anyhow::anyhow!("a fault of this service"));
    assert!(matches!(*fault, ControlResponse::ToolCallFailed { .. }));
}

/// The shared executor's refusals keep their code here, and a busy service or
/// publication keeps its retry.
#[test]
fn a_refusal_of_the_shared_executor_keeps_its_code_or_its_retry() {
    use airk_core::evidence_read::EvidenceRefused;
    let mut error = EvidenceRefused::ScopedReadUnavailable.error();
    assert_eq!(code(*from_evidence(&error)), "scoped_read_unavailable");
    error.code = "publication_busy".into();
    error.retryable = true;
    error.retry_after_ms = Some(250);
    let ControlResponse::Retry(retry) = *from_evidence(&error) else {
        panic!("retry expected")
    };
    assert_eq!(retry.code, "publication_busy");
    assert_eq!(retry.retry_after_ms.get(), 250);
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
    // A step that finishes in time keeps its answer. One that would start
    // after the read's end does not start.
    let step = || async { Ok::<_, Stopped>(7) };
    assert_eq!(within(&caller, step()).await.ok(), Some(7));
    assert!(within(&context, step()).await.is_err());
}

/// The caller that leaves ends the step it was waiting for, and no folder is
/// opened after it.
#[tokio::test]
async fn a_caller_that_leaves_ends_the_step_at_once() {
    let left = tokio_util::sync::CancellationToken::new();
    let context = ReadAttemptContext::new(Instant::now() + Duration::from_secs(600), left.clone());
    let waiting = async {
        left.cancel();
        std::future::pending::<Result<(), Stopped>>().await
    };
    let ended = tokio::time::timeout(Duration::from_secs(60), within(&context, waiting))
        .await
        .expect("the step ends with its caller, long before its deadline");
    assert!(ended.is_err());
    let mut opened = false;
    let next = within(&context, async {
        opened = true;
        Ok::<_, Stopped>(())
    });
    assert!(next.await.is_err());
    assert!(!opened);
}

// SPDX-License-Identifier: Apache-2.0
use super::*;

#[tokio::test(start_paused = true)]
async fn a_slow_combined_member_still_verifies_under_the_original_request_deadline() -> Result<()> {
    let started = TimerInstant::now();
    let parent = started + Duration::from_secs(12);
    let (release, held) = tokio::sync::oneshot::channel();
    let submissions = Mutex::new(Vec::new());
    let verify = |index: u8| {
        let submissions = &submissions;
        async move {
            verify_member_projection(
                json!({"index":index,"hits":[{"citation":{"path":"retained.rs"}}]}),
                MemberAllocation {
                    index_id: IndexId::from_identity(Incarnation::from_bytes([index; 16])),
                    limit: 6,
                    max_bytes: 8192,
                    deadline_ms: 6000,
                    verification_max_sources: 4,
                    verification_max_bytes: 16384,
                    verification_deadline_ms: 120000,
                },
                VerificationControls {
                    verification: Some(VerificationMode::Report),
                    verification_deadline_ms: Some(4000),
                    ..Default::default()
                },
                2,
                parent,
                move |request| async move {
                    let NativeRead::VerifyProjection {
                        mut value,
                        allocation,
                        receipt_bytes_budget,
                        ..
                    } = request
                    else {
                        panic!("expected VerifyProjection");
                    };
                    let allocation = allocation.expect("admitted source and byte limits");
                    assert_eq!(allocation.max_sources, 4);
                    assert_eq!(allocation.max_bytes, 16384);
                    assert_eq!(
                        allocation.deadline_ms,
                        VerificationAllocation::REQUEST_DEADLINE
                    );
                    assert_eq!(receipt_bytes_budget, Some(16384));
                    assert_eq!(value["index"], index);
                    submissions.lock().unwrap().push((index, started.elapsed()));
                    value["source_verification"] = json!({
                        "status":"verified",
                        "requirements_satisfied":true,
                        "sources":[{"state":"matched"}]
                    });
                    Ok(value)
                },
            )
            .await
        }
    };
    let reads = async {
        tokio::join!(verify(1), async {
            held.await.expect("member gate remains live");
            verify(2).await
        })
    };
    tokio::pin!(reads);
    for advance in [Duration::ZERO, Duration::from_secs(8)] {
        tokio::time::advance(advance).await;
        tokio::select! {
            biased;
            _ = &mut reads => panic!("combined read completed before the slow member's source arrived"),
            () = std::future::ready(()) => {}
        }
        assert_eq!(*submissions.lock().unwrap(), [(1, Duration::ZERO)]);
    }
    release.send(()).expect("admitted member");
    let (fast, slow) = reads.await;
    assert_eq!(
        *submissions.lock().unwrap(),
        [(1, Duration::ZERO), (2, Duration::from_secs(8))]
    );
    for result in [fast, slow] {
        let body = canonical_body(&result);
        assert_eq!(body["source_verification"]["status"], "verified");
        assert_eq!(
            body["source_verification"]["sources"][0]["state"],
            "matched"
        );
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn expired_combined_member_never_submits_verification() {
    let deadline = TimerInstant::now();
    let result = verify_member_projection(
        json!({"hits":[{"citation":{"path":"retained.rs"}}]}),
        MemberAllocation {
            index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            limit: 1,
            max_bytes: 8192,
            deadline_ms: 0,
            verification_max_sources: 4,
            verification_max_bytes: 16384,
            verification_deadline_ms: 120000,
        },
        VerificationControls {
            verification: Some(VerificationMode::Require),
            ..Default::default()
        },
        1,
        deadline,
        |_| async { panic!("verification was submitted after the original request expired") },
    )
    .await;
    let body = canonical_body(&result);
    let refusal = json!({"code":"verification_deadline_exhausted","retryable":false,
        "query_submitted":false,"verification_performed":false,"query_replay_safe":false});
    assert_eq!(body["error"], refusal);
    assert_eq!(
        body["source_verification_observation"],
        json!({"state":"not_submitted","requested_mode":"require","error":refusal})
    );
    assert!(body.get("source_verification").is_none());
}

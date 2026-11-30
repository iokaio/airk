// SPDX-License-Identifier: Apache-2.0

use super::*;

#[test]
fn iterator_stops_inside_a_scan_after_cancellation() {
    let cancelled = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&cancelled, None),
        ScanLimits {
            matches: 2,
            bytes: 5,
        },
    );
    let mut items = budget.iter([1, 2, 3]);
    assert_eq!(items.next(), Some(Ok(1)));
    cancelled.store(true, Ordering::Relaxed);
    assert_eq!(items.next(), Some(Err(Stop::Cancelled)));
    assert_eq!(items.next(), None);
    assert_eq!(budget.charge_bytes(1), Err(Stop::Cancelled));
}

#[test]
fn long_line_checks_cancellation_between_chunks_and_latches_limits() {
    let cancelled = AtomicBool::new(false);
    let limits = ScanLimits {
        matches: 1,
        bytes: 4096,
    };
    let budget = ScanBudget::new(StopToken::new(&cancelled, None), limits);
    let line = [b'x'; 4096];
    let mut chunks = budget.byte_chunks(&line, 4096).unwrap();
    assert_eq!(chunks.next(), Some(Ok(&line[..1024])));
    cancelled.store(true, Ordering::Relaxed);
    assert_eq!(chunks.next(), Some(Err(Stop::Cancelled)));
    assert_eq!(chunks.next(), None);

    cancelled.store(false, Ordering::Relaxed);
    let budget = ScanBudget::new(StopToken::new(&cancelled, None), limits);
    assert!(matches!(budget.byte_chunks(&line, 4095), Err(Stop::Limit)));
    assert_eq!(budget.charge_bytes(1), Err(Stop::Limit));

    let budget = ScanBudget::new(
        StopToken::new(&cancelled, None),
        ScanLimits {
            bytes: 1024,
            ..limits
        },
    );
    let mut chunks = budget.byte_chunks(&line, 4096).unwrap();
    assert_eq!(chunks.next(), Some(Ok(&line[..1024])));
    assert_eq!(chunks.next(), Some(Err(Stop::Limit)));
    assert_eq!(chunks.next(), None);
}

#[test]
fn checked_decimal_parsing_refuses_out_of_range_and_ambiguous_tokens() {
    assert_eq!(checked_u64("18446744073709551615"), Some(u64::MAX));
    assert_eq!(checked_u64("18446744073709551616"), None);
    assert_eq!(checked_i64("-9223372036854775808"), Some(i64::MIN));
    assert_eq!(checked_i64("-9223372036854775809"), None);
    assert_eq!(checked_i64("9223372036854775808"), None);
    assert_eq!(checked_usize("2048"), Some(2048));
    assert_eq!(checked_usize("18446744073709551616"), None);
    for invalid in ["", "-1", "+1", " 1", "1e2", "1.0", "１２", "1_000"] {
        assert_eq!(checked_u64(invalid), None, "{invalid}");
    }
}

#[test]
fn bounds_and_expiry_have_distinct_outcomes() {
    let flag = AtomicBool::new(false);
    let budget = ScanBudget::new(
        StopToken::new(&flag, None),
        ScanLimits {
            matches: 2,
            bytes: 9,
        },
    );
    assert_eq!(budget.charge_matches(2), Ok(()));
    assert_eq!(budget.charge_matches(1), Err(Stop::Limit));
    assert_eq!(budget.charge_bytes(10), Err(Stop::Limit));
    assert_eq!(budget.charge_bytes(9), Err(Stop::Limit));
    assert_eq!(
        StopToken::new(&flag, Some(Instant::now())).checkpoint(),
        Err(Stop::Late)
    );
}

#[tokio::test]
async fn discarding_an_iterator_error_does_not_allow_partial_delivery() {
    let gate = Arc::new(Gate::new(1));
    let mut job = Resolution::begin(
        &gate,
        "scan".to_owned(),
        Instant::now() + Duration::from_secs(2),
        FALLBACK_RESERVE,
    )
    .unwrap();
    let result = job
        .blocking(
            ScanLimits {
                matches: 1,
                bytes: 8,
            },
            |budget| {
                // Even a caller that mistakes the prefix for a complete result cannot deliver it.
                budget.iter([1, 2]).flatten().collect::<Vec<_>>()
            },
        )
        .await;
    assert_eq!(result, Err(Stop::Limit));
}

#[tokio::test]
async fn timeout_keeps_the_admission_until_the_blocking_job_exits() {
    let gate = Arc::new(Gate::new(1));
    let (started, saw_start) = tokio::sync::oneshot::channel();
    let (release, wait_for_release) = std::sync::mpsc::channel();
    let held = Arc::clone(&gate);
    let waiter = tokio::spawn(async move {
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut resolution =
            Resolution::begin(&held, "a".into(), deadline, FALLBACK_RESERVE).unwrap();
        resolution
            .blocking(
                ScanLimits {
                    matches: 1,
                    bytes: 1,
                },
                move |_| {
                    started.send(()).unwrap();
                    wait_for_release.recv().unwrap();
                },
            )
            .await
    });
    saw_start.await.unwrap();
    assert_eq!(waiter.await.unwrap(), Err(Stop::Late));
    assert_eq!(gate.job_count(), 1);
    release.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while gate.job_count() != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn one_lease_spans_search_and_worker_and_releases_after_panic() {
    let gate = Arc::new(Gate::new(1));
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut lease =
        Resolution::begin(&gate, "a".to_owned(), deadline, Duration::from_millis(100)).unwrap();
    lease
        .search(async {
            assert!(matches!(
                Resolution::begin(&gate, "a".to_owned(), deadline, Duration::ZERO),
                Err(Stop::Busy)
            ));
            assert!(matches!(
                Resolution::begin(&gate, "b".to_owned(), deadline, Duration::ZERO),
                Err(Stop::Busy)
            ));
        })
        .await
        .unwrap();
    let result = lease
        .blocking(
            ScanLimits {
                matches: 1,
                bytes: 1,
            },
            |_| -> () {
                panic!("test worker failure");
            },
        )
        .await;
    assert_eq!(result, Err(Stop::Failed));
    drop(lease);
    assert!(Resolution::begin(&gate, "a".to_owned(), deadline, Duration::ZERO).is_ok());
}

// SPDX-License-Identifier: Apache-2.0
use super::*;

#[tokio::test(start_paused = true)]
async fn exact_reap_of_one_lost_member_keeps_the_other_unsettled() -> anyhow::Result<()> {
    use airk_core::{identity::Incarnation, service::WorkerIdentity};

    let first = WorkerIdentity {
        service: Incarnation::from_bytes([1; 16]),
        worker: Incarnation::from_bytes([2; 16]),
        project: "ab".repeat(32).parse()?,
        fencing_generation: 1,
    };
    let second = WorkerIdentity {
        worker: Incarnation::from_bytes([3; 16]),
        ..first
    };
    let reaps = Arc::new(AtomicUsize::new(0));
    let observed = reaps.clone();
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(5), Default::default())
            .with_worker_reap_observer(Arc::new(move |worker| {
                let count = observed.load(Ordering::Acquire);
                Ok((worker == first && count >= 1) || (worker == second && count >= 2))
            }));
    let first_reap = context.wait_for_worker_reap(first);
    let second_reap = context.wait_for_worker_reap(second);
    tokio::pin!(first_reap, second_reap);
    assert!(futures::poll!(&mut first_reap).is_pending());
    assert!(futures::poll!(&mut second_reap).is_pending());
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    reaps.store(1, Ordering::Release);
    assert!(tokio::time::timeout_at(deadline, first_reap).await?);
    assert!(context.native_completion_unsettled());
    reaps.store(2, Ordering::Release);
    assert!(tokio::time::timeout_at(deadline, second_reap).await?);
    assert!(!context.native_completion_unsettled());
    Ok(())
}

#[test]
fn controlled_deadline_and_shared_member_credit_allow_only_one_wait() {
    let now = Instant::now();
    let original = ReadAttemptContext::new(now + Duration::from_secs(1), CancellationToken::new());
    let short = original.narrowed(now + Duration::from_millis(50));
    assert!(
        !short.reserve_at(now),
        "the full wait must fit strictly inside original budget"
    );
    let member = original.narrowed(now + Duration::from_millis(51));
    assert!(member.reserve_at(now));
    assert!(
        !original.reserve_at(now),
        "members must not mint another retry credit"
    );
    assert_eq!(
        original.narrowed(now + Duration::from_secs(10)).deadline(),
        original.deadline()
    );
}

/// A short wait inside the kernel ends with the read that asked for it.
#[test]
fn a_read_waits_until_its_deadline_and_no_longer_than_its_caller() {
    let now = Instant::now();
    let caller = CancellationToken::new();
    let original = ReadAttemptContext::new(now + Duration::from_secs(1), caller.clone());
    let waits = original.narrowed(now + Duration::from_millis(50)).waits();
    assert!(waits(now + Duration::from_millis(49)));
    assert!(!waits(now + Duration::from_millis(50)));
    caller.cancel();
    assert!(!waits(now));
}

#[test]
fn canceled_read_cannot_reserve_or_reset_credit() {
    let canceled = CancellationToken::new();
    let original =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(1), canceled.clone());
    canceled.cancel();
    assert!(!original.reserve_at(Instant::now()));
    assert!(!original.retry_spent.load(Ordering::Acquire));
}

#[test]
fn original_native_retry_budget_must_fit_the_complete_wait_without_reset() {
    let now = Instant::now();
    let original =
        ReadAttemptContext::new(now + Duration::from_secs(125), CancellationToken::new());
    for remaining_ms in [0, 49, 50] {
        let native = original
            .clone()
            .with_native_retry_deadline(now + Duration::from_millis(remaining_ms));
        assert!(!native.reserve_at(now));
        assert!(!original.retry_spent.load(Ordering::Acquire));
    }
    let native = original
        .clone()
        .with_native_retry_deadline(now + Duration::from_millis(51));
    assert_eq!(
        native
            .clone()
            .with_native_retry_deadline(now + Duration::from_secs(5))
            .selection_deadline(),
        now + Duration::from_millis(51)
    );
    assert!(native.reserve_at(now));
    assert!(
        !original.reserve_at(now),
        "native and aggregate share the single retry credit"
    );
}

#[tokio::test]
async fn cancellation_interrupts_one_reserved_wait_without_releasing_its_credit() {
    let canceled = CancellationToken::new();
    let original =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(1), canceled.clone());
    let waiter = original.clone();
    let task = tokio::spawn(async move { waiter.wait_for_selection_admission().await });
    while !original.retry_spent.load(Ordering::Acquire) {
        tokio::task::yield_now().await;
    }
    canceled.cancel();
    assert!(!task.await.unwrap());
    assert!(!original.wait_for_selection_admission().await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_local_handler_retries_only_selection_preflight() -> anyhow::Result<()> {
    use std::fs::OpenOptions;
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    std::fs::write(source.path().join("fixture.md"), "# retained fixture\n")?;
    let kernel = airk_kernel::Kernel::open_service_collection(
        source.path(),
        Some(data.path().into()),
        "fixture",
    )?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let mut tools = crate::local::LocalTools::new(kernel.clone()).await?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(data.path().join("collections-1.4/fixture/manifest.lock"))?;
    lock.try_lock()?;
    let context = ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(5),
        CancellationToken::new(),
    );
    let waiting = context.clone();
    let release = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !waiting.retry_spent.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(lock);
    });
    let reply = tools
        .index_status(Default::default(), Some(context.clone()))
        .await?;
    release.join().unwrap();
    assert_ne!(reply.is_error, Some(true));
    assert!(context.retry_spent.load(Ordering::Acquire));
    tools.close().await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_worker_proof_is_typed_preflight_only_and_legacy_does_not_mint_it()
-> anyhow::Result<()> {
    use std::fs::OpenOptions;
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    std::fs::write(source.path().join("fixture.md"), "# fixture\n")?;
    let kernel = airk_kernel::Kernel::open_service_collection(
        source.path(),
        Some(data.path().into()),
        "fixture",
    )?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let mut tools = crate::local::LocalTools::new(kernel.clone()).await?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(data.path().join("collections-1.4/fixture/manifest.lock"))?;
    lock.try_lock()?;
    let context = ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(5),
        CancellationToken::new(),
    )
    .remote_admission();
    let refused = tools
        .index_status(Default::default(), Some(context.clone()))
        .await?;
    assert_eq!(refused.is_error, Some(true));
    assert!(context.selection_admission_refused());
    assert!(
        !context.retry_spent.load(Ordering::Acquire),
        "worker must not consume frontend credit"
    );
    drop(lock);
    let mut server = crate::IndexStatusReader::new(kernel.clone());
    let body_context = ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(5),
        CancellationToken::new(),
    )
    .remote_admission();
    server.read_attempt = Some(body_context.clone());
    let failed = server
        .execute(airk_core::usage::UsageOperation::Status, |_| {
            Err::<serde_json::Value, _>(anyhow::Error::new(
                airk_kernel::retrieval_retry::SelectionReadAdmissionContention,
            ))
        })
        .await;
    assert_eq!(failed.is_error, Some(true));
    assert!(
        !body_context.selection_admission_refused(),
        "body failure cannot authorize replay"
    );
    tools.close().await?;
    Ok(())
}

#[test]
fn agent_tool_limits_follow_the_native_operations() {
    for (tool, native, allowance, limit) in [
        ("project_overview", "overview", 125, Some(120)),
        ("search", "find_code", 125, Some(120)),
        ("read_source", "read_document", 5, Some(5)),
        ("airk_help", "help", 125, None),
    ] {
        let allowance = Duration::from_secs(allowance);
        assert_eq!(
            airk_core::read_attempt::read_budget_for_tool(tool),
            allowance
        );
        assert_eq!(
            airk_core::read_attempt::read_budget_for_tool(native),
            allowance
        );
        assert_eq!(evidence_limit(tool), limit.map(Duration::from_secs));
        assert_eq!(evidence_limit(tool), evidence_limit(native));
        let call = ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(300),
            Default::default(),
        )
        .for_call(tool);
        assert_eq!(call.read_ceiling(), allowance);
        assert!(call.deadline() <= Instant::now() + allowance);
    }
}

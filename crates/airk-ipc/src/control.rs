// SPDX-License-Identifier: Apache-2.0
//! I1 control transport: one framed request per connection with bounded
//! deadlines, the `registry_busy` retry window, and the Health identity check.
//! Moved verbatim from `service_runtime` (split plan G2); the baseline-gate
//! policy stays with the service wrappers that call these functions.
use super::endpoint as local_ipc;
use airk_core::service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION};
use anyhow::{Context, Result, ensure};
use std::{path::Path, time::Duration};

pub async fn registry_busy_retry<F, Fut>(request: F) -> Result<ControlResponse>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<ControlResponse>>,
{
    registry_busy_retry_until(None, request).await
}

/// [`registry_busy_retry`] whose retry window also ends at the caller's absolute `deadline`: no
/// retry is admitted, and no backoff sleeps, past that instant.
pub async fn registry_busy_retry_until<F, Fut>(
    deadline: Option<tokio::time::Instant>,
    mut request: F,
) -> Result<ControlResponse>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<ControlResponse>>,
{
    let window = tokio::time::Instant::now() + Duration::from_secs(3);
    let deadline = deadline.map_or(window, |caller| caller.min(window));
    let mut response = request().await?;
    for millis in [
        airk_core::service::REGISTRY_BUSY_RETRY_MS.get(),
        200,
        400,
        600,
        700,
        800,
    ] {
        if !matches!(&response, ControlResponse::Failure { code } if code == "registry_busy") {
            break;
        }
        let next = tokio::time::Instant::now() + Duration::from_millis(millis);
        if next >= deadline {
            break;
        }
        tokio::time::sleep_until(next).await;
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        // Keep the existing timeout for an accepted in-flight request. A
        // transport timeout is uncertain and must never trigger another send.
        response = request().await?;
    }
    Ok(response)
}

pub async fn request_once(
    root: &Path,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<airk_core::identity::Incarnation>,
) -> Result<ControlResponse> {
    Ok(
        request_once_inner(root, method, version, expected_instance, None, false)
            .await?
            .0,
    )
}

/// A one-shot request confined to the caller's original monotonic deadline.
pub async fn request_once_before(
    root: &Path,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<airk_core::identity::Incarnation>,
    deadline: tokio::time::Instant,
) -> Result<ControlResponse> {
    Ok(request_once_inner(
        root,
        method,
        version,
        expected_instance,
        Some(deadline),
        false,
    )
    .await?
    .0)
}

/// Retain the native service process before making a one-shot request.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub async fn request_once_attested(
    root: &Path,
    method: ControlMethod,
    version: &str,
) -> Result<(ControlResponse, local_ipc::NativePeer)> {
    let (response, peer) = request_once_inner(root, method, version, None, None, true).await?;
    Ok((
        response,
        peer.context("native service witness unavailable")?,
    ))
}

/// How long one control request waits for its response.
pub fn response_budget(method: &ControlMethod) -> Duration {
    if matches!(
        method,
        ControlMethod::ObserveUpgradeCheckpoint { .. }
            | ControlMethod::WorkbenchRecordsOwner { .. }
    ) {
        Duration::from_secs(30)
    } else if matches!(method, ControlMethod::UpgradeRecoveryProbe { .. }) {
        Duration::from_secs(10)
    } else if matches!(method, ControlMethod::Connect { .. }) {
        Duration::from_secs(20)
    } else if let ControlMethod::ToolsCall { tool, .. } = method {
        // The service runs the call under the tool's context (125 s, or
        // Answer's 605 s), plus 10 s for the reply.
        airk_core::read_attempt::read_budget_for_tool(tool) + Duration::from_secs(10)
    } else {
        Duration::from_secs(5)
    }
}

/// The absolute deadline a request carries from its original read attempt, if any.
fn native_deadline(method: &ControlMethod) -> Result<Option<tokio::time::Instant>> {
    Ok(match method {
        ControlMethod::ArbiterFocusRank { request }
        | ControlMethod::ArbiterResidentFocusRank { request } => {
            let sampled_at = tokio::time::Instant::now();
            let remaining = arbiter_remaining(
                Some(request.read_attempt),
                request.remaining_ms,
                host_read_clock(),
                airk_process::monotonic::now_ns()?,
            )?;
            Some(
                sampled_at
                    .checked_add(remaining)
                    .context("Focus native deadline overflow")?,
            )
        }
        ControlMethod::ArbiterContextAction { request } => {
            let sampled_at = tokio::time::Instant::now();
            let remaining = answer_arbiter_remaining(
                Some(request.read_attempt),
                request.remaining_ms,
                host_read_clock(),
                airk_process::monotonic::now_ns()?,
            )?;
            Some(
                sampled_at
                    .checked_add(remaining)
                    .context("Joint Arbiter native deadline overflow")?,
            )
        }
        // Answer /3 loop calls: Answer's ceiling, from the original attempt.
        ControlMethod::ArbiterScoreCards { request } => {
            let sampled_at = tokio::time::Instant::now();
            let remaining = answer_arbiter_remaining(
                Some(request.read_attempt),
                request.remaining_ms,
                host_read_clock(),
                airk_process::monotonic::now_ns()?,
            )?;
            Some(
                sampled_at
                    .checked_add(remaining)
                    .context("loop card native deadline overflow")?,
            )
        }
        ControlMethod::ArbiterFocusBatch { request } => {
            let sampled_at = tokio::time::Instant::now();
            let remaining = answer_arbiter_remaining(
                Some(request.read_attempt),
                request.remaining_ms,
                host_read_clock(),
                airk_process::monotonic::now_ns()?,
            )?;
            Some(
                sampled_at
                    .checked_add(remaining)
                    .context("batched Focus native deadline overflow")?,
            )
        }
        ControlMethod::ArbiterNextRead { request } => {
            // Sample Tokio first so clock conversion can only shorten the
            // original same-host absolute expiry, never add sampling time.
            let sampled_at = tokio::time::Instant::now();
            let remaining = arbiter_remaining(
                request.read_attempt,
                request.remaining_ms,
                host_read_clock(),
                airk_process::monotonic::now_ns()?,
            )?;
            Some(
                sampled_at
                    .checked_add(remaining)
                    .context("Arbiter native deadline overflow")?,
            )
        }
        ControlMethod::ToolsCall {
            tool,
            read_attempt: Some(attempt),
            ..
        } => {
            let sampled_at = tokio::time::Instant::now();
            let remaining = read_remaining(
                tool,
                *attempt,
                host_read_clock(),
                airk_process::monotonic::now_ns()?,
            )?;
            Some(
                sampled_at
                    .checked_add(remaining)
                    .context("Original native read deadline overflow")?,
            )
        }
        _ => None,
    })
}

/// One absolute deadline for a whole control request: its response budget, shortened by any
/// deadline the request carries from its original read. A caller passes the same instant to
/// every stage of the request, including checks it makes before sending.
pub fn request_deadline(method: &ControlMethod) -> Result<tokio::time::Instant> {
    let budget = tokio::time::Instant::now() + response_budget(method);
    Ok(native_deadline(method)?.map_or(budget, |native| native.min(budget)))
}

async fn request_once_inner(
    root: &Path,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<airk_core::identity::Incarnation>,
    caller_deadline: Option<tokio::time::Instant>,
    attest_peer: bool,
) -> Result<(ControlResponse, Option<local_ipc::NativePeer>)> {
    let response_deadline = response_budget(&method);
    let original_deadline = native_deadline(&method)?;
    let original_deadline = original_deadline.into_iter().chain(caller_deadline).min();
    ensure!(
        original_deadline.is_none_or(|deadline| tokio::time::Instant::now() < deadline),
        "Original native deadline exhausted before connect"
    );
    let response_budget = method.response_frame_budget();
    let request_budget = method.request_frame_budget();
    let address = local_ipc::endpoint(root, "control")?;
    let connect = local_ipc::connect(&address);
    let mut stream = if let Some(deadline) = original_deadline {
        tokio::time::timeout_at(
            deadline.min(tokio::time::Instant::now() + Duration::from_secs(5)),
            connect,
        )
        .await
        .context("Original native read connect deadline exceeded")??
    } else {
        tokio::time::timeout(Duration::from_secs(5), connect).await??
    };
    let peer = attest_peer
        .then(|| local_ipc::server_peer(&stream))
        .transpose()?;
    let request = ControlRequest {
        protocol: PROTOCOL_VERSION,
        expected_instance,
        method,
    };
    let response = exchange_once(
        &mut stream,
        &request,
        request_budget,
        response_budget,
        response_deadline,
        original_deadline,
    )
    .await?;
    if let ControlResponse::Health { observation } = &response {
        ensure!(
            observation.protocol == PROTOCOL_VERSION
                && observation.version == version
                && observation.user == local_ipc::current_user()?,
            "incompatible native service identity"
        );
    }
    Ok((response, peer))
}

fn host_read_clock() -> airk_core::read_attempt::ReadClock {
    if cfg!(windows) {
        airk_core::read_attempt::ReadClock::WindowsPerformanceCounter
    } else {
        airk_core::read_attempt::ReadClock::UnixMonotonic
    }
}

fn read_remaining(
    tool: &str,
    attempt: airk_core::read_attempt::ReadAttemptBudget,
    clock: airk_core::read_attempt::ReadClock,
    now_ns: u64,
) -> Result<Duration> {
    let remaining = attempt.remaining_for_tool(tool, clock, now_ns)?;
    ensure!(
        !remaining.is_zero(),
        "Original native read deadline exhausted before send"
    );
    Ok(remaining)
}

/// Focus and next-read methods: 120,000 ms, even inside an Answer attempt.
fn arbiter_remaining(
    attempt: Option<airk_core::read_attempt::ReadAttemptBudget>,
    remaining_ms: u64,
    clock: airk_core::read_attempt::ReadClock,
    now_ns: u64,
) -> Result<Duration> {
    arbiter_remaining_within(attempt, remaining_ms, 120_000, clock, now_ns)
}

/// Answer-only methods (Context actions, and the loop's card scoring added in
/// L4): Answer's ceiling, `MAX_ANSWER_ARBITER_REMAINING_MS` (600,000 ms).
fn answer_arbiter_remaining(
    attempt: Option<airk_core::read_attempt::ReadAttemptBudget>,
    remaining_ms: u64,
    clock: airk_core::read_attempt::ReadClock,
    now_ns: u64,
) -> Result<Duration> {
    arbiter_remaining_within(
        attempt,
        remaining_ms,
        airk_core::read_attempt::MAX_ANSWER_ARBITER_REMAINING_MS,
        clock,
        now_ns,
    )
}

fn arbiter_remaining_within(
    attempt: Option<airk_core::read_attempt::ReadAttemptBudget>,
    remaining_ms: u64,
    ceiling_ms: u64,
    clock: airk_core::read_attempt::ReadClock,
    now_ns: u64,
) -> Result<Duration> {
    ensure!(
        (1..=ceiling_ms).contains(&remaining_ms),
        "invalid Arbiter remaining budget"
    );
    let remaining = attempt
        .context("native Arbiter attempt budget required")?
        .remaining_at(clock, now_ns)?
        .min(Duration::from_millis(remaining_ms))
        .min(Duration::from_millis(ceiling_ms));
    ensure!(
        !remaining.is_zero(),
        "Original native read deadline exhausted before send"
    );
    Ok(remaining)
}

async fn exchange_once<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    stream: &mut S,
    request: &ControlRequest,
    request_budget: usize,
    response_budget: usize,
    response_deadline: Duration,
    original_deadline: Option<tokio::time::Instant>,
) -> Result<ControlResponse> {
    let exchange = async {
        if let Some(deadline) = original_deadline {
            // Encoding is synchronous. Recheck after it and before the first
            // write so crossing expiry while encoding cannot send a request.
            let mut frame = Vec::new();
            crate::frame::write_frame_limited(&mut frame, request, request_budget)?;
            ensure!(
                tokio::time::Instant::now() < deadline,
                "Original native read deadline exhausted before send"
            );
            use tokio::io::AsyncWriteExt;
            tokio::time::timeout_at(
                deadline.min(tokio::time::Instant::now() + Duration::from_secs(5)),
                async {
                    stream.write_all(&frame).await?;
                    stream.flush().await
                },
            )
            .await
            .context("Original native read write deadline exceeded")??;
        } else {
            local_ipc::write_message_limited(
                stream,
                request,
                Duration::from_secs(5),
                request_budget,
            )
            .await?;
        }
        let read_budget = if let Some(deadline) = original_deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            ensure!(
                !remaining.is_zero(),
                "Original native read deadline exhausted before response"
            );
            remaining
        } else {
            response_deadline
        };
        local_ipc::read_message_limited(stream, read_budget, response_budget)
            .await?
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "service disconnected before control response",
                )
                .into()
            })
    };
    if let Some(deadline) = original_deadline {
        tokio::time::timeout_at(deadline, exchange)
            .await
            .context("Original native read deadline exhausted in exchange")?
    } else {
        exchange.await
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod retry_until_tests {
    use super::*;

    fn busy() -> ControlResponse {
        ControlResponse::Failure {
            code: "registry_busy".into(),
        }
    }

    /// Run `retry` on a paused clock; return the attempts made and how far past `deadline` the
    /// clock stood when it returned.
    fn attempts(deadline_after: Duration) -> (usize, Duration) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        runtime.block_on(async {
            let deadline = tokio::time::Instant::now() + deadline_after;
            let mut count = 0usize;
            let response = registry_busy_retry_until(Some(deadline), || {
                count += 1;
                async { Ok(busy()) }
            })
            .await
            .expect("busy response");
            assert!(matches!(response, ControlResponse::Failure { .. }));
            (
                count,
                tokio::time::Instant::now().saturating_duration_since(deadline),
            )
        })
    }

    /// Retry admission and every backoff sleep stop at the caller's instant, not three seconds.
    #[test]
    fn busy_retries_stop_at_the_callers_deadline() {
        assert_eq!(
            attempts(Duration::from_millis(50)),
            (1, Duration::ZERO),
            "slept past a 50 ms deadline"
        );
        assert_eq!(
            attempts(Duration::from_millis(150)),
            (2, Duration::ZERO),
            "slept past a 150 ms deadline"
        );
        // Without a nearer deadline the three-second window still allows every backoff step.
        let (count, late) = attempts(Duration::from_secs(60));
        assert_eq!((count, late), (7, Duration::ZERO));
    }
}

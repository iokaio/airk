// SPDX-License-Identifier: Apache-2.0
//! I1 control transport: one framed request per connection with bounded
//! deadlines, the `registry_busy` retry window, and the Health identity check.
//! Moved verbatim from `service_runtime` (split plan G2); the baseline-gate
//! policy stays with the service wrappers that call these functions.
use super::endpoint as local_ipc;
use airk_core::service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION};
use anyhow::{Context, Result, ensure};
use std::{path::Path, time::Duration};

const STARTUP_HEALTH_RESPONSE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
enum Connection {
    Standard,
    Existing,
}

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
        let millis = match &response {
            ControlResponse::Failure { code } if code == "registry_busy" => millis,
            ControlResponse::Retry(retry) if retry.code == "registry_busy" => {
                millis.max(retry.retry_after_ms.get())
            }
            _ => break,
        };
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

/// Send one request to an existing endpoint, leaving its creation to the service.
pub async fn request_once(
    root: &Path,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<airk_core::identity::Incarnation>,
) -> Result<ControlResponse> {
    request_once_inner(
        root,
        method,
        version,
        expected_instance,
        None,
        Connection::Existing,
        None,
    )
    .await
}

/// As [`request_once`], confined to the caller's original monotonic deadline.
pub async fn request_once_before(
    root: &Path,
    method: ControlMethod,
    version: &str,
    expected_instance: Option<airk_core::identity::Incarnation>,
    deadline: tokio::time::Instant,
) -> Result<ControlResponse> {
    request_once_inner(
        root,
        method,
        version,
        expected_instance,
        Some(deadline),
        Connection::Existing,
        None,
    )
    .await
}

/// Send one read-only Health probe during start, including the probe before launch.
/// A post-launch probe shares the start operation's original readiness deadline.
pub async fn startup_health(
    root: &Path,
    version: &str,
    deadline: Option<tokio::time::Instant>,
) -> Result<ControlResponse> {
    request_once_inner(
        root,
        ControlMethod::Health,
        version,
        None,
        deadline,
        Connection::Standard,
        Some(STARTUP_HEALTH_RESPONSE),
    )
    .await
}

/// Observe the existing control endpoint without creating a Unix socket directory
/// or identity receipt for a service that has not started.
pub async fn observe_health(
    root: &Path,
    version: &str,
    deadline: Option<tokio::time::Instant>,
) -> Result<ControlResponse> {
    request_once_inner(
        root,
        ControlMethod::Health,
        version,
        None,
        deadline,
        Connection::Existing,
        Some(STARTUP_HEALTH_RESPONSE),
    )
    .await
}

/// How long one control request waits for its response.
pub fn response_budget(method: &ControlMethod) -> Duration {
    if matches!(
        method,
        ControlMethod::Health | ControlMethod::ObserveUpgradeCheckpoint { .. }
    ) {
        Duration::from_secs(30)
    } else if matches!(method, ControlMethod::UpgradeRecoveryProbe { .. }) {
        Duration::from_secs(10)
    } else if matches!(method, ControlMethod::Connect { .. }) {
        Duration::from_secs(20)
    } else if let Some((operation, _)) = native_read(method) {
        // The read keeps its native allowance plus 10 seconds for this reply.
        airk_core::read_attempt::read_budget_for_tool(operation) + Duration::from_secs(10)
    } else if matches!(
        method,
        ControlMethod::CatalogApply { request, .. }
            if matches!(
                request.operation,
                airk_core::catalog_management::CatalogOperation::ChangeIndexPolicy { .. }
                    | airk_core::catalog_management::CatalogOperation::BeginIndexSourceChange { .. }
            )
    ) {
        // Folder changes may wait briefly (up to 5 s) for a running automatic
        // check to yield at a safe point before applying the change.
        Duration::from_secs(12)
    } else if matches!(
        method,
        ControlMethod::CatalogIndexSetupMeasure { .. } | ControlMethod::CatalogPolicyMeasure { .. }
    ) {
        // The registry checks the review first. The service then measures for
        // at most 27 seconds and answers with what it has.
        Duration::from_secs(35)
    } else if method.is_registry_observation() {
        airk_core::service::REGISTRY_OBSERVATION_REPLY_BUDGET + Duration::from_secs(2)
    } else {
        Duration::from_secs(5)
    }
}

/// The operation of a native evidence read, with the deadline it carries.
fn native_read(
    method: &ControlMethod,
) -> Option<(&str, Option<airk_core::read_attempt::ReadAttemptBudget>)> {
    match method {
        ControlMethod::IndexStatus { read_attempt, .. } => Some((
            airk_core::read_attempt::INDEX_STATUS_OPERATION,
            Some(*read_attempt),
        )),
        ControlMethod::AgentTool {
            name, read_attempt, ..
        } => Some((name, Some(*read_attempt))),
        ControlMethod::LocationTree { request } => Some((
            airk_core::location_tree::TREE_OPERATION,
            Some(request.read_attempt),
        )),
        ControlMethod::EvidenceRead { request } => {
            Some((request.operation.tool(), Some(request.read_attempt)))
        }
        _ => None,
    }
}

/// The absolute deadline a request carries from its original read attempt, if any.
fn native_deadline(method: &ControlMethod) -> Result<Option<tokio::time::Instant>> {
    let Some((operation, Some(attempt))) = native_read(method) else {
        return Ok(None);
    };
    let sampled_at = tokio::time::Instant::now();
    let remaining = read_remaining(
        operation,
        attempt,
        host_read_clock(),
        airk_process::monotonic::now_ns()?,
    )?;
    Ok(Some(
        sampled_at
            .checked_add(remaining)
            .context("Original native read deadline overflow")?,
    ))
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
    connection: Connection,
    response_override: Option<Duration>,
) -> Result<ControlResponse> {
    let response_deadline = response_override.unwrap_or_else(|| response_budget(&method));
    let original_deadline = native_deadline(&method)?;
    let original_deadline = original_deadline.into_iter().chain(caller_deadline).min();
    ensure!(
        original_deadline.is_none_or(|deadline| tokio::time::Instant::now() < deadline),
        "Original native deadline exhausted before connect"
    );
    let response_budget = method.response_frame_budget();
    let request_budget = method.request_frame_budget();
    let existing = matches!(connection, Connection::Existing);
    let address = if existing {
        local_ipc::existing_endpoint(root, "control")?
    } else {
        local_ipc::endpoint(root, "control")?
    };
    let connect = async {
        if existing {
            local_ipc::connect_existing(&address).await
        } else {
            local_ipc::connect(&address).await
        }
    };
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
    Ok(response)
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

async fn exchange_once<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    stream: &mut S,
    request: &ControlRequest,
    request_budget: usize,
    response_budget: usize,
    response_deadline: Duration,
    original_deadline: Option<tokio::time::Instant>,
) -> Result<ControlResponse> {
    let health = matches!(request.method, ControlMethod::Health);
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
            if health {
                remaining.min(response_deadline)
            } else {
                remaining
            }
        } else {
            response_deadline
        };
        let response =
            local_ipc::read_message_limited(stream, read_budget, response_budget).await?;
        // Preserve the typed frame timeout when the Health read uses the last of the caller's
        // budget. A frame ready after the deadline still cannot satisfy the caller.
        if health
            && original_deadline.is_some_and(|deadline| tokio::time::Instant::now() >= deadline)
        {
            return Err(local_ipc::FrameReadTimeout.into());
        }
        response.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "service disconnected before control response",
            )
            .into()
        })
    };
    if let Some(deadline) = original_deadline.filter(|_| !health) {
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

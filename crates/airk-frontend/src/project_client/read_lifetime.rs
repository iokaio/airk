// SPDX-License-Identifier: Apache-2.0
//! One owned IPC exchange outlives its caller until completion or exact reap.
use super::*;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

/// Own the exchange independently of its waiter. A protected evidence read can
/// hear that a member channel failed while the exchange retains its custody.
pub(super) async fn exchange<S>(
    stream: S,
    query: Query,
    identity: airk_core::service::WorkerIdentity,
    scope: Option<airk_core::service::ScopedReadRef>,
    context: airk_mcp::read_attempt::ReadAttemptContext,
) -> Result<(Result<protocol::QueryResult>, Option<S>)>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let evidence_member = matches!(
        query.native,
        Some(airk_core::native_reads::NativeRead::EvidenceRead(_))
    );
    let (lost, notice) = if evidence_member && context.reports_worker_exchange_loss() {
        let (lost, notice) = tokio::sync::oneshot::channel();
        (Some(lost), Some(notice))
    } else {
        (None, None)
    };
    let exchange = tokio::spawn(submit(stream, query, identity, scope, context, None, lost));
    if let Some(notice) = notice
        && notice.await.is_ok()
    {
        return Ok((
            Err(anyhow::anyhow!("native evidence member exchange failed")),
            None,
        ));
    }
    exchange.await.context("native read owner failed")
}

async fn submit<S>(
    mut stream: S,
    query: Query,
    identity: airk_core::service::WorkerIdentity,
    scope: Option<airk_core::service::ScopedReadRef>,
    context: airk_mcp::read_attempt::ReadAttemptContext,
    status: Option<airk_host::read_attempt::member::StatusPhaseObserver>,
    lost: Option<tokio::sync::oneshot::Sender<()>>,
) -> (Result<protocol::QueryResult>, Option<S>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    let fixture_trace = query.native.as_ref().and_then(|_| {
        let directory = std::env::var_os("AIRK_TEST_EVIDENCE_DELIVERY_GATE")?;
        std::fs::OpenOptions::new()
            .append(true)
            .open(std::path::PathBuf::from(directory).join("read-trace"))
            .ok()
    });
    let mark = |phase| {
        if let Some(status) = &status {
            status(phase);
        }
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        if let Some(mut file) = fixture_trace.as_ref() {
            use std::io::Write;
            let _ = writeln!(file, "{phase} project={}", identity.project);
        }
    };
    mark("member_ipc_submit_started");
    // Serialization errors are provably before the first transport write.
    let mut frame = Vec::new();
    if let Err(error) = crate::service_ipc::write_frame(&mut frame, &query) {
        return (Err(error.into()), Some(stream));
    }
    if context.cancellation().is_cancelled() || Instant::now() >= context.deadline() {
        return (
            Err(anyhow::anyhow!("native read canceled before submission")),
            Some(stream),
        );
    }
    let write = tokio::time::timeout(
        context
            .deadline()
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(5)),
        async {
            stream.write_all(&frame).await?;
            stream.flush().await
        },
    );
    let submitted = tokio::select! {
        biased;
        _ = context.cancellation().cancelled() => Err(anyhow::anyhow!("native read canceled during submission")),
        result = write => result.context("native frame write deadline exceeded").and_then(|result| result.map_err(Into::into)),
    };
    let response = match submitted {
        Err(error) => Err(error),
        Ok(()) => {
            mark("member_ipc_request_flushed");
            // The complete frame may already be executing. A caller deadline or
            // canceled HTTP wait suppresses delivery, never the accepted owner.
            // The worker's existing hard-reap budget is the tool's ceiling (125 s,
            // or Answer's 605 s). A later transport timeout is still UNKNOWN and
            // must await native reap below.
            // An Answer reply arrives in the Answer frame (change-log entry 53).
            local_ipc::read_message_limited::<_, protocol::QueryResult>(
                &mut stream,
                airk_core::read_attempt::read_budget_for_tool(&query.tool) + Duration::from_secs(5),
                query.native.as_ref().map_or_else(
                    || airk_core::service::query_reply_frame(&query.tool),
                    airk_core::service::native_reply_frame,
                ),
            )
            .await
            .and_then(|response| response.context("native query disconnected before completion"))
            .and_then(|response| {
                if let Some(admission) = &response.read_admission {
                    ensure!(
                        query
                            .read_attempt
                            .is_some_and(|attempt| attempt.request_id == admission.request_id)
                            && admission.identity == identity
                            && admission.scope == protocol::reply_scope(scope)
                            && !response.rebind,
                        "native selection admission proof differs from the submitted request"
                    );
                }
                Ok(response)
            })
        }
    };
    match response {
        Ok(response) => {
            mark("member_ipc_reply_read");
            #[cfg(all(windows, debug_assertions, feature = "test-support"))]
            if fixture_trace.is_some() && response.read_admission.is_some() {
                mark("member_ipc_refused_before_handler");
            }
            (Ok(response), Some(stream))
        }
        Err(error) => {
            mark("member_ipc_exchange_failed");
            // Drop BOTH directions before observing reap. Never resume a frame
            // after partial write/read or treat EOF/elapsed time as settlement.
            drop(stream);
            if let Some(lost) = lost {
                // A failed channel supplies no evidence. The detached owner
                // below still holds custody and asks for exact worker reap.
                let _ = lost.send(());
            }
            #[cfg(all(windows, debug_assertions, feature = "test-support"))]
            if let Some(mut file) = fixture_trace.as_ref() {
                use std::io::Write;
                let _ = writeln!(
                    file,
                    "member_ipc_error project={}: {error:#}",
                    identity.project
                );
            }
            if context.wait_for_worker_reap(identity).await {
                mark("member_ipc_exact_reap_observed");
            }
            (Err(error), None)
        }
    }
}

#[cfg(test)]
mod tests;

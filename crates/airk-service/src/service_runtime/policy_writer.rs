// SPDX-License-Identifier: Apache-2.0
//! Original native read custody reaches the ACTUAL outer I1 byte writer.
use airk_core::{evidence_read::EvidenceRefused, service::ControlResponse};
use airk_mcp::read_attempt::ReadAttemptContext;
use anyhow::Context as _;
use std::{
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
    task::{Context, Poll},
    time::Duration,
};
use tokio::io::AsyncWrite;

/// Deliver one response under the custody of its read. Until the stream has
/// accepted a byte of it, a read that lost its custody is answered with the
/// fixed, evidence-free refusal instead, in the reply form of its method. Once
/// a byte is out, every write must finish under that custody or the frame
/// stops where it is.
pub(super) async fn write_response<S: AsyncWrite + Unpin>(
    stream: &mut S,
    context: &ReadAttemptContext,
    form: Form,
    response: &ControlResponse,
    limit: usize,
) -> anyhow::Result<()> {
    let started = AtomicBool::new(false);
    let written = guarded(stream, context, &form, response, limit, &started).await;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    super::evidence_read::delivery_gate::trace(format_args!(
        "delivery cancelled={} started={} written={}",
        context.cancellation().is_cancelled(),
        started.load(Ordering::Relaxed),
        written.is_ok()
    ));
    if started.load(Ordering::Relaxed) {
        return written;
    }
    let Err(error) = written else {
        return Ok(());
    };
    match refusal(context, &form) {
        Some(refusal) => {
            crate::local_ipc::write_message_limited(stream, &refusal, WRITE_TIMEOUT, limit).await
        }
        None => {
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            super::evidence_read::delivery_gate::trace(format_args!(
                "unstarted reply closed without fallback"
            ));
            Err(error)
        }
    }
}

const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// How the method of a reply refuses a read whose reply may no longer start.
#[derive(PartialEq, Eq)]
pub(super) enum Form {
    /// `EvidenceRead`: its typed error.
    Evidence,
    /// `AgentTool`: the tool result with the refusal that an agent receives.
    AgentTool,
    /// Any other read, and a chunk of an Admin reply: the channel's fixed
    /// refusal. Its passed deadline closes the channel.
    Other,
}

impl Form {
    /// The form of the reply that `method` will get.
    pub(super) fn of_method(method: &airk_core::service::ControlMethod) -> Self {
        use airk_core::service::ControlMethod;
        match method {
            ControlMethod::EvidenceRead { .. } => Self::Evidence,
            ControlMethod::AgentTool { .. } => Self::AgentTool,
            _ => Self::Other,
        }
    }
}

async fn guarded<S: AsyncWrite + Unpin>(
    stream: &mut S,
    context: &ReadAttemptContext,
    form: &Form,
    response: &ControlResponse,
    limit: usize,
    started: &AtomicBool,
) -> anyhow::Result<()> {
    super::tools_call::require_live(context)?;
    if refusal(context, form).is_some() {
        anyhow::bail!("the read lost its custody before its reply started");
    }
    tokio::time::timeout_at(tokio::time::Instant::from_std(context.deadline()), async {
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        let mut fixture_stream = super::evidence_read::delivery_gate::TreePipe::new(
            stream,
            matches!(response, ControlResponse::LocationTree { .. }),
        );
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        let stream = &mut fixture_stream;
        let mut writer = PolicyWriter {
            inner: stream,
            context,
            started,
        };
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        if super::evidence_read::delivery_gate::split_frame() {
            write_fixture_frame(&mut writer, response, limit).await?;
            if !matches!(response, ControlResponse::AdminNativeChunk { chunk } if !chunk.done) {
                context.complete_delivery();
            }
            return Ok(());
        }
        crate::local_ipc::write_message_limited(&mut writer, response, WRITE_TIMEOUT, limit)
            .await?;
        if !matches!(response, ControlResponse::AdminNativeChunk { chunk } if !chunk.done) {
            context.complete_delivery();
        }
        Ok(())
    })
    .await
    .context("original native delivery deadline exhausted")?
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
async fn write_fixture_frame<S: AsyncWrite + Unpin>(
    writer: &mut PolicyWriter<'_, S>,
    response: &ControlResponse,
    limit: usize,
) -> anyhow::Result<()> {
    use super::evidence_read::delivery_gate::{Step, hold};
    use tokio::io::AsyncWriteExt;
    let mut frame = Vec::new();
    airk_ipc::frame::write_frame_limited(&mut frame, response, limit)?;
    tokio::time::timeout(WRITE_TIMEOUT, async {
        writer.write_all(&frame[..1]).await?;
        hold(Step::Frame, writer.context)
            .await
            .map_err(|_| std::io::Error::other("frame rendezvous ended"))?;
        writer.write_all(&frame[1..]).await?;
        writer.flush().await
    })
    .await
    .context("native frame write deadline exceeded")??;
    Ok(())
}

/// The fixed refusal of a read whose reply may no longer start, or none while
/// it may. Only the evidence operations have a refusal for their own passed
/// deadline; another read's channel just closes.
fn refusal(context: &ReadAttemptContext, form: &Form) -> Option<ControlResponse> {
    let typed = |code: EvidenceRefused| ControlResponse::EvidenceReadFailed {
        error: Box::new(code.error()),
    };
    let agent = |code: EvidenceRefused| ControlResponse::ToolResult {
        result: super::evidence_read::agent::refused(code.error()),
    };
    if context.cancellation().is_cancelled() {
        return None;
    }
    let expired = std::time::Instant::now() >= context.deadline()
        // The read may have ended by its own limit before that.
        || context
            .check_delivery_live()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::TimedOut);
    if expired {
        let expired = EvidenceRefused::ReadAttemptExpired;
        return match form {
            Form::Evidence => Some(typed(expired)),
            Form::AgentTool => Some(agent(expired)),
            Form::Other => None,
        };
    }
    let code = context.source_delivery_refusal()?;
    let error = || super::evidence_read::service_code(code);
    Some(match form {
        Form::Evidence => ControlResponse::EvidenceReadFailed { error: error() },
        Form::AgentTool => ControlResponse::ToolResult {
            result: super::evidence_read::agent::refused(*error()),
        },
        Form::Other => {
            use airk_core::service::ManagementRetry;
            if let Some(hint) = ManagementRetry::for_catalog_read(code) {
                ControlResponse::Retry(hint)
            } else {
                ControlResponse::Failure { code: code.into() }
            }
        }
    })
}

pub(super) struct PolicyWriter<'a, S> {
    pub inner: &'a mut S,
    pub context: &'a ReadAttemptContext,
    /// Set once the stream has accepted a byte of the frame.
    pub started: &'a AtomicBool,
}
impl<S: AsyncWrite + Unpin> AsyncWrite for PolicyWriter<'_, S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = &mut *self;
        this.context.poll_delivery(&mut || {
            this.context.poll_source_delivery(&mut || {
                if let Err(error) = this.context.check_delivery_live() {
                    return Poll::Ready(Err(error));
                }
                let written = Pin::new(&mut *this.inner).poll_write(cx, bytes);
                if matches!(written, Poll::Ready(Ok(count)) if count > 0) {
                    this.started.store(true, Ordering::Relaxed);
                }
                written
            })
        })
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        this.context
            .poll_delivery(&mut || {
                this.context.poll_source_delivery(&mut || {
                    if let Err(error) = this.context.check_delivery_live() {
                        return Poll::Ready(Err(error));
                    }
                    Pin::new(&mut *this.inner)
                        .poll_flush(cx)
                        .map(|result| result.map(|()| 0))
                })
            })
            .map(|result| result.map(|_| ()))
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        // Cleanup may close a revoked exchange; it does not disclose bytes.
        Pin::new(&mut *self.inner).poll_shutdown(cx)
    }
}

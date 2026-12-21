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
    window: Option<&super::window_plane::ReadGrant>,
    form: Form,
    response: &ControlResponse,
    limit: usize,
) -> anyhow::Result<()> {
    let started = AtomicBool::new(false);
    let written = guarded(stream, context, window, &form, response, limit, &started).await;
    if started.load(Ordering::Relaxed) {
        return written;
    }
    let Err(error) = written else {
        return Ok(());
    };
    match refusal(context, window, &form) {
        Some(refusal) => {
            crate::local_ipc::write_message_limited(stream, &refusal, WRITE_TIMEOUT, limit).await
        }
        None => Err(error),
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
    /// A Find or Read tool call: the channel's fixed refusal, and the typed
    /// error in the tool shape for its own passed deadline.
    EvidenceTool,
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
            ControlMethod::ToolsCall { tool, .. } if super::evidence_read::is_tool(tool) => {
                Self::EvidenceTool
            }
            _ => Self::Other,
        }
    }
}

async fn guarded<S: AsyncWrite + Unpin>(
    stream: &mut S,
    context: &ReadAttemptContext,
    window: Option<&super::window_plane::ReadGrant>,
    form: &Form,
    response: &ControlResponse,
    limit: usize,
    started: &AtomicBool,
) -> anyhow::Result<()> {
    super::tools_call::require_live(context)?;
    if refusal(context, window, form).is_some() {
        anyhow::bail!("the read lost its custody before its reply started");
    }
    tokio::time::timeout_at(tokio::time::Instant::from_std(context.deadline()), async {
        let mut writer = PolicyWriter {
            inner: stream,
            context,
            window,
            started,
        };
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

/// The fixed refusal of a read whose reply may no longer start, or none while
/// it may. Only the evidence operations have a refusal for their own passed
/// deadline; another read's channel just closes.
fn refusal(
    context: &ReadAttemptContext,
    window: Option<&super::window_plane::ReadGrant>,
    form: &Form,
) -> Option<ControlResponse> {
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
            Form::EvidenceTool => Some(ControlResponse::ToolResult {
                result: super::evidence_read::tool_failure(&expired.error()),
            }),
            Form::Other => None,
        };
    }
    let code = match window.map(|window| window.confirm_delivery()) {
        Some(Err(code)) if code == super::window_plane::WINDOW_UNKNOWN => {
            super::window_plane::WINDOW_UNKNOWN
        }
        Some(Err(_)) => super::scope_grant::SCOPE_UNAVAILABLE,
        Some(Ok(())) | None
            if matches!(
                context.poll_source_delivery(&mut || Poll::Ready(Ok(0))),
                Poll::Ready(Err(_))
            ) =>
        {
            super::scope_grant::SCOPE_UNAVAILABLE
        }
        _ => return None,
    };
    Some(match form {
        Form::Evidence => typed(EvidenceRefused::ScopedReadUnavailable),
        Form::AgentTool => agent(EvidenceRefused::ScopedReadUnavailable),
        _ => ControlResponse::Failure {
            code: code.to_owned(),
        },
    })
}

pub(super) struct PolicyWriter<'a, S> {
    pub inner: &'a mut S,
    pub context: &'a ReadAttemptContext,
    pub window: Option<&'a super::window_plane::ReadGrant>,
    /// Set once the stream has accepted a byte of the frame.
    pub started: &'a AtomicBool,
}
fn with_window<T>(
    window: Option<&super::window_plane::ReadGrant>,
    effect: impl FnOnce() -> Poll<std::io::Result<T>>,
) -> Poll<std::io::Result<T>> {
    match window {
        Some(window) => window.with_live(effect).unwrap_or_else(|code| {
            Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                code,
            )))
        }),
        None => effect(),
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for PolicyWriter<'_, S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = &mut *self;
        with_window(this.window, || {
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
        })
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        with_window(this.window, || {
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
        })
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        // Cleanup may close a revoked exchange; it does not disclose bytes.
        Pin::new(&mut *self.inner).poll_shutdown(cx)
    }
}

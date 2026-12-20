// SPDX-License-Identifier: Apache-2.0
//! Original native read custody reaches the ACTUAL outer I1 byte writer.
use airk_mcp::read_attempt::ReadAttemptContext;
use std::{
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::AsyncWrite;

/// Choose a typed, evidence-free refusal before starting an authenticated response.
/// After the first byte, every write must finish under the original custody or fail.
pub(super) async fn write_response<S: AsyncWrite + Unpin>(
    stream: &mut S,
    context: &ReadAttemptContext,
    window: Option<&super::window_plane::ReadGrant>,
    response: &airk_core::service::ControlResponse,
    limit: usize,
) -> anyhow::Result<()> {
    use airk_core::service::ControlResponse;
    use anyhow::Context as _;
    use std::time::Duration;

    super::tools_call::require_live(context)?;
    tokio::time::timeout_at(tokio::time::Instant::from_std(context.deadline()), async {
        let write_timeout = Duration::from_secs(5);
        let source_revoked = || {
            matches!(
                context.poll_source_delivery(&mut || Poll::Ready(Ok(0))),
                Poll::Ready(Err(_))
            )
        };
        let code = match window.map(|window| window.confirm_delivery()) {
            Some(Err(code)) if code == super::window_plane::WINDOW_UNKNOWN => {
                Some(super::window_plane::WINDOW_UNKNOWN)
            }
            Some(Err(_)) => Some(super::scope_grant::SCOPE_UNAVAILABLE),
            Some(Ok(())) if source_revoked() => Some(super::scope_grant::SCOPE_UNAVAILABLE),
            // The folder tree, and any refusal that names no evidence.
            None if matches!(
                response,
                ControlResponse::LocationTree { .. } | ControlResponse::Failure { .. }
            ) && source_revoked() =>
            {
                Some(super::scope_grant::SCOPE_UNAVAILABLE)
            }
            _ => None,
        };
        if let Some(code) = code {
            // Only the locally chosen, fixed refusal goes onto this stream.
            let refusal = ControlResponse::Failure {
                code: code.to_owned(),
            };
            return crate::local_ipc::write_message_limited(stream, &refusal, write_timeout, limit)
                .await;
        }
        let mut writer = PolicyWriter {
            inner: stream,
            context,
            window,
        };
        crate::local_ipc::write_message_limited(&mut writer, response, write_timeout, limit)
            .await?;
        if !matches!(response, ControlResponse::AdminNativeChunk { chunk } if !chunk.done) {
            context.complete_delivery();
        }
        Ok(())
    })
    .await
    .context("original native delivery deadline exhausted")?
}

pub(super) struct PolicyWriter<'a, S> {
    pub inner: &'a mut S,
    pub context: &'a ReadAttemptContext,
    pub window: Option<&'a super::window_plane::ReadGrant>,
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
                    Pin::new(&mut *this.inner).poll_write(cx, bytes)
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

// SPDX-License-Identifier: Apache-2.0
//! The private status call uses this bound view for its original attempt.
use super::*;
use crate::{
    read_attempt::ReadAttemptContext,
    remote::{ReadyFuture, RemoteFuture},
};

pub(super) fn bind_backend(
    backend: Arc<dyn RemoteTools>,
    limit: usize,
    context: ReadAttemptContext,
) -> BoundNative {
    BoundNative {
        backend,
        context,
        limit,
    }
}
pub(super) struct BoundNative {
    backend: Arc<dyn RemoteTools>,
    context: ReadAttemptContext,
    limit: usize,
}
impl RemoteTools for BoundNative {
    fn scoped_scope(&self) -> Option<crate::remote::ScopedScope> {
        self.backend.scoped_scope()
    }
    fn query_concurrency(&self) -> usize {
        self.limit
    }
    /// A health probe, not a read: it does not draw on the read attempt.
    fn service_startup(
        &self,
        instance: airk_core::identity::Incarnation,
    ) -> crate::remote::StartupFuture<'_> {
        self.backend.service_startup(instance)
    }
    fn prepare(&self) -> ReadyFuture<'_> {
        Box::pin(async move {
            self.context.require_live()?;
            tokio::select! {
                biased;
                _ = self.context.cancellation().cancelled() => Err(crate::read_attempt::ReadAttemptClosed.into()),
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(self.context.deadline())) => Err(crate::remote::PreparationExpired.into()),
                result = self.backend.prepare() => result,
            }
        })
    }
    fn call(&self, tool: String, arguments: Map<String, Value>) -> RemoteFuture<'_> {
        self.call_with_capacity(tool, arguments, self.limit)
    }
    fn call_with_capacity(
        &self,
        tool: String,
        arguments: Map<String, Value>,
        limit: usize,
    ) -> RemoteFuture<'_> {
        Box::pin(async move {
            self.context.require_live()?;
            self.backend
                .call_with_read_context(tool, arguments, limit, self.context.clone())
                .await
        })
    }
}

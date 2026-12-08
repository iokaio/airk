// SPDX-License-Identifier: Apache-2.0
//! Owner-private publication metadata for one combined member call.
use airk_core::{
    identity::Sha256Digest,
    index_catalog::IndexId,
    scoped_reads::ScopedSourceProjection,
    service::{ProjectBinding, ScopedReadRef, WorkerIdentity},
};
use rmcp::model::CallToolResult;
use std::sync::{Arc, OnceLock};

type Projection = Result<ScopedSourceProjection, serde_json::Value>;

/// A separate slot for each submission. Only validated metadata leaves the
/// native owner. Its reader, source policy and SQLite transaction stay local.
pub struct MemberReadCapture {
    index: IndexId,
    project: ProjectBinding,
    fingerprint: Sha256Digest,
    origin_requested: bool,
    projection: OnceLock<Projection>,
    local_delivery: std::sync::atomic::AtomicBool,
}

impl MemberReadCapture {
    pub fn new(
        index: IndexId,
        project: ProjectBinding,
        fingerprint: Sha256Digest,
        origin_requested: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            index,
            project,
            fingerprint,
            origin_requested,
            projection: OnceLock::new(),
            local_delivery: false.into(),
        })
    }

    pub fn matches(&self, worker: WorkerIdentity, scope: ScopedReadRef) -> bool {
        worker.project == self.project
            && worker.service == scope.selection.service_instance
            && scope.index_id == self.index
            && scope.fingerprint == self.fingerprint
    }

    pub fn submission(&self) -> Arc<Self> {
        Self::new(
            self.index,
            self.project,
            self.fingerprint,
            self.origin_requested,
        )
    }

    pub fn projection(&self) -> Option<&Projection> {
        self.projection.get()
    }

    pub fn delivered_projection(&self) -> Option<&Projection> {
        if self.has_local_delivery() {
            self.projection()
        } else {
            None
        }
    }

    pub fn has_local_delivery(&self) -> bool {
        self.local_delivery
            .load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn delivered(&self, submitted: &Self) {
        if let Some(projection) = submitted.projection() {
            let _ = self.projection.set(projection.clone());
        }
        self.local_delivery
            .store(true, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn bind(&self, kernel: &airk_kernel::Kernel) -> anyhow::Result<airk_kernel::Kernel> {
        anyhow::ensure!(
            kernel.scoped_read_fingerprint()? == Some(self.fingerprint),
            airk_core::scoped_reads::ScopeReadRefused
        );
        kernel.for_scoped_read_request()
    }

    pub(crate) fn observe(&self, kernel: &airk_kernel::Kernel, result: &CallToolResult) {
        if result.is_error == Some(true) {
            return;
        }
        let Some(body) = result
            .content
            .first()
            .and_then(|block| block.as_text())
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text.text).ok())
        else {
            return;
        };
        if !airk_core::combined_reads::member_requires_source_projection(
            &body,
            self.origin_requested,
        ) {
            return;
        }
        let Some(expected) = airk_core::combined_reads::member_publication_token(&body)
            .and_then(|token| token.parse().ok())
        else {
            return;
        };
        let projection = kernel
            .scoped_source_projection(self.project, expected)
            .map_err(|error| {
                crate::response::scoped_error_result(kernel, &error)
                    .content
                    .iter()
                    .find_map(|block| {
                        block
                            .as_text()
                            .and_then(|text| serde_json::from_str(&text.text).ok())
                    })
                    .unwrap_or(serde_json::Value::Null)
            });
        let _ = self.projection.set(projection);
    }
}

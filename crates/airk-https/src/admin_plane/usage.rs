// SPDX-License-Identifier: Apache-2.0
//! The counts of agent calls (Decision 191), for the signed-in owner: the page
//! of one admitted browser session and the native Admin session of the editor.
//!
//! This is the only way through the service to those counts. The native control
//! methods, `/mcp` and `/api/v1` have none.
use super::*;
use airk_core::agent_usage::{AgentUsage, AgentUsageRequest};
use contract::{Authorization, local};

/// Reads the counts of this moment, or says with a code why it cannot.
pub type AgentUsageReader = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<AgentUsage, &'static str>> + Send>>
        + Send
        + Sync,
>;

/// The file or the catalog is held for a moment.
const RETRY_MS: std::num::NonZeroU64 = std::num::NonZeroU64::new(1_000).unwrap();

impl AdminPlane {
    /// Serve the counts to the signed-in owner.
    pub fn with_agent_usage(mut self, reader: AgentUsageReader) -> Self {
        self.agent_usage = Some(reader);
        self
    }

    /// The read of one admitted browser session. Its reply ends with it.
    pub(super) async fn page_usage(
        &self,
        body: &[u8],
        session: access::SessionWatch,
    ) -> Result<HttpResponse, AdminCode> {
        self.for_session(session.clone(), async {
            let reply = self.agent_usage(body).await?;
            if self.browser_access.holds(&session).await {
                Ok(reply)
            } else {
                Err(AdminCode::AdminSessionInvalid)
            }
        })
        .await
    }

    /// The caller has admitted the owner's session.
    pub(super) async fn agent_usage(&self, body: &[u8]) -> Result<HttpResponse, AdminCode> {
        let operation = local::USAGE_READ_OPERATION;
        self.require_native_admission()?;
        local::decode_object::<AgentUsageRequest>(body)?;
        self.require_local_row(operation, Authorization::AdminLocalRead)?;
        let reader = self.agent_usage.as_ref().ok_or(AdminCode::NotYetServed)?;
        Ok(match reader().await {
            Ok(usage) => success(
                operation,
                serde_json::to_value(usage).map_err(|_| AdminCode::AdminInternal)?,
            ),
            Err(code) => native(
                operation,
                ControlResponse::Retry(airk_core::service::ManagementRetry {
                    code: code.into(),
                    retry_after_ms: RETRY_MS,
                }),
            ),
        })
    }
}

#[cfg(test)]
mod tests;

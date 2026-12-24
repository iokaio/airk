// SPDX-License-Identifier: Apache-2.0
//! Private same-machine read budgets. Wall-clock time never grants extra time.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Time the native read owns before transport delivery.
pub const READ_OPERATION_BUDGET: Duration = Duration::from_secs(120);
/// Time reserved for delivery of the completed result.
pub const READ_DELIVERY_OVERHEAD: Duration = Duration::from_secs(5);
/// Upper allowance for an ordinary native read and its delivery.
pub const MAX_READ_BUDGET: Duration = READ_OPERATION_BUDGET.saturating_add(READ_DELIVERY_OVERHEAD);
/// The complete allowance for an exact document read.
pub const DOCUMENT_READ_BUDGET: Duration = Duration::from_secs(5);

#[cfg(test)]
mod budget_cases;

/// Operation used for the owner's index status read.
pub const INDEX_STATUS_OPERATION: &str = "status";

/// The native read allowance for a tool. An exact document read has its own deadline.
pub fn read_budget_for_tool(tool: &str) -> Duration {
    if matches!(
        crate::tool_names::operation(tool),
        crate::tool_names::READ_DOCUMENT | crate::tool_names::AGENT_READ_SOURCE
    ) {
        DOCUMENT_READ_BUDGET
    } else {
        MAX_READ_BUDGET
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadClock {
    UnixMonotonic,
    WindowsPerformanceCounter,
}

/// Worker Query budgets use their existing peer feature-version gate. The
/// owner IPC reads require strict refusal by older closed readers,
/// with no missing-budget fallback after sending a supplied parent. Existing
/// service/grant identities still fence the same-machine, same-boot connection.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadAttemptBudget {
    pub schema: u32,
    pub request_id: crate::identity::Incarnation,
    pub clock: ReadClock,
    pub expires_monotonic_ns: u64,
    pub remaining_ns: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_retry_expires_monotonic_ns: Option<u64>,
}

impl ReadAttemptBudget {
    /// The remaining time bounded by the general native read allowance.
    pub fn remaining_at(self, clock: ReadClock, now_ns: u64) -> Result<Duration> {
        self.remaining_within(clock, now_ns, MAX_READ_BUDGET)
    }

    /// The remaining time when the tool is known: refuses an attempt longer
    /// than that tool's [`read_budget_for_tool`].
    pub fn remaining_for_tool(self, tool: &str, clock: ReadClock, now_ns: u64) -> Result<Duration> {
        self.remaining_within(clock, now_ns, read_budget_for_tool(tool))
    }

    fn remaining_within(
        self,
        clock: ReadClock,
        now_ns: u64,
        ceiling: Duration,
    ) -> Result<Duration> {
        ensure!(
            self.schema == 1 && self.clock == clock,
            "unsupported native read clock"
        );
        ensure!(
            self.remaining_ns <= ceiling.as_nanos() as u64,
            "native read budget exceeds limit"
        );
        ensure!(
            self.native_retry_expires_monotonic_ns
                .is_none_or(|deadline| deadline <= self.expires_monotonic_ns),
            "native settings retry deadline exceeds read deadline"
        );
        let remaining = self
            .expires_monotonic_ns
            .saturating_sub(now_ns)
            .min(self.remaining_ns);
        Ok(Duration::from_nanos(remaining))
    }
}

#[cfg(test)]
mod tests;

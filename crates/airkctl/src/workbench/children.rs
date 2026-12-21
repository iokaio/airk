// SPDX-License-Identifier: Apache-2.0
//! Workbench-only child command projections.
use crate::contract::workbench_agent::WorkbenchAgentOutcome;

pub(super) mod mcp;
pub(super) mod pipe;

pub(super) fn refused(code: &str) -> WorkbenchAgentOutcome {
    WorkbenchAgentOutcome::Refused {
        code: code.into(),
        retryable: false,
    }
}

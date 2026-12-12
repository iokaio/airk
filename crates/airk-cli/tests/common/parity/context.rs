// SPDX-License-Identifier: Apache-2.0
//! Compare canonical tool envelopes across negotiated MCP framing versions.

use anyhow::{Context, Result, ensure};
use serde_json::Value;

/// Only the actually negotiated older MCP framing omits this SDK constant.
pub fn negotiated_mcp_pair(left: &Value, right: &Value, protocol: &str) -> Result<(Value, Value)> {
    ensure!(
        matches!(
            protocol,
            "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25" | "2026-07-28"
        ),
        "unknown actual negotiated MCP protocol"
    );
    let mut left = left.clone();
    if protocol != "2026-07-28" {
        ensure!(
            right.get("resultType").is_none(),
            "negotiated older MCP wire retained resultType"
        );
        if let Some(kind) = left
            .as_object_mut()
            .context("native envelope")?
            .remove("resultType")
        {
            ensure!(kind == "complete", "unknown native result discriminator");
        }
    }
    Ok((left, right.clone()))
}

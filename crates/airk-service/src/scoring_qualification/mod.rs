// SPDX-License-Identifier: Apache-2.0
//! Native verification entry points for the built-in gte scorer.

/// Verify the embedded classifier and evaluate frozen panel row zero.
/// With timing enabled, also grade all 30 logits and measure one eight-pair request.
#[cfg(feature = "local-inference")]
pub fn verify_runtime(timing: bool) -> anyhow::Result<serde_json::Value> {
    crate::service_runtime::verify_workbench_runtime(timing)
}

/// Measure scoring on the process-wide CPU pool.
#[cfg(feature = "local-inference")]
pub fn verify_threads(args: &[String]) -> anyhow::Result<serde_json::Value> {
    crate::service_runtime::verify_workbench_threads(args)
}

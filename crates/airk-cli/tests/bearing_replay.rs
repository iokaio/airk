// SPDX-License-Identifier: Apache-2.0
//! Bearing replay through the same private native service as `agent_hooks`.
mod bearing;
mod common;

#[test]
fn bearing_replay() -> anyhow::Result<()> {
    bearing::replay::run()
}

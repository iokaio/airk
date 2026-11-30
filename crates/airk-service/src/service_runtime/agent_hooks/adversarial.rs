// SPDX-License-Identifier: Apache-2.0
//! Bearing Phase 6A adversarial regression suite: the scenario data and its schema
//! check. Each `adversarial/scenarios/<case>.toml` reproduces deep-review failure
//! scenarios on synthetic trees. The real-dispatcher runner is the `adversarial`
//! module of the `agent_hooks` integration test in `airk-cli`, which needs the
//! native build; this module checks the files themselves on every build.
#[cfg(test)]
mod tests;

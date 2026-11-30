// SPDX-License-Identifier: Apache-2.0
//! Bearing Phase 6A adversarial regression suite, one test per case. It is a
//! separate target, outside the native hook gate (`--test agent_hooks --test
//! bearing_replay`), because each scenario starts and indexes its own service.
mod adversarial;
mod common;

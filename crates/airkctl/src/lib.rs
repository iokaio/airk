// SPDX-License-Identifier: Apache-2.0
//! `airk`, the AIRK command-line client (split plan §6).
//!
//! This crate owns the I2 contract (`contract`): arguments, output, exit
//! classes, the version handshake and the editor session frames. It reaches the
//! service only over I1 plus the documented exceptions, and never links the
//! kernel, store, retrieval, ingest or MCP crates (U27).
pub mod admin;
pub mod agents;
pub mod cli;
pub mod contract;
pub mod install;
pub mod journal;
pub mod lifecycle;
pub mod logs;
pub(crate) mod portable;
pub mod record;
pub mod registration;
pub mod repair;
pub mod saved_state;
pub mod service;
pub(crate) mod setup_receipt;
pub mod start;
pub mod uninstall;

pub(crate) fn own_digest() -> Option<String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(std::env::current_exe().ok()?).ok()?;
    let digest = Sha256::digest(bytes);
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

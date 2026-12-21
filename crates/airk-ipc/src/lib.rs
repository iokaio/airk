// SPDX-License-Identifier: Apache-2.0
//! Same-user local transport for AIRK (split plan §10.1, U27): owner-only
//! endpoints with peer checks (`endpoint`), the length-prefixed JSON frame codec
//! (`frame`) and the I1 control request (`control`). See `CONTRACT.md`.
//! Transport only: no registry, store, kernel or MCP dependency.
pub mod agent_clients;
pub mod case_files;
pub mod control;
pub mod endpoint;
pub mod frame;
pub mod http_access;
pub mod install_reader;
pub mod install_shortcut;
pub mod personal_skills;
pub mod portable;
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub mod portable_fixture;
pub mod private_record;
pub mod tcp_peer;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod workbench;

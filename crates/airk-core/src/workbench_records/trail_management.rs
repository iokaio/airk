// SPDX-License-Identifier: Apache-2.0
//! Native management inputs and outcomes for retained Activity trail sessions.

use super::WorkbenchId;
use crate::identity::Sha256Digest;
use crate::index_catalog::IndexId;
use serde::{Deserialize, Serialize};

pub const TRAIL_SESSIONS_TOOL: &str = "workbench_trail_sessions";
pub const TRAIL_SESSIONS_SCHEMA: &str = "airk.workbench.trail-sessions/1";

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrailSessionsQuery {
    pub after: Option<WorkbenchId>,
}

#[derive(Debug, Serialize)]
pub struct TrailSessionsPage {
    pub schema: &'static str,
    pub index_id: IndexId,
    pub sessions: Vec<WorkbenchId>,
    pub next_after: Option<WorkbenchId>,
    pub scan_limited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TrailRemovalPlan {
    pub session_id: WorkbenchId,
    pub last_sequence: u64,
    pub event_count: u32,
    pub snapshot_sha256: Sha256Digest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrailRemovalRefusal {
    Missing,
    OutsideScope,
    PreviewChanged,
    TooManyEvents,
}

impl TrailRemovalRefusal {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Missing => "workbench_trail_session_missing",
            Self::OutsideScope => "workbench_trail_session_scope_refused",
            Self::PreviewChanged => "workbench_trail_removal_preview_changed",
            Self::TooManyEvents => "workbench_trail_removal_limit",
        }
    }
}

impl std::fmt::Display for TrailRemovalRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for TrailRemovalRefusal {}

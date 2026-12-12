// SPDX-License-Identifier: Apache-2.0
//! Typed bindings authenticated by the future native cursor codec.

use super::{Capture, MAX_JSON_INTEGER, ReadRefusal, WorkReadRef};
use crate::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::{IndexId, SourceRootId},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Roots form a set. Reordering a selection does not invalidate its cursor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CursorScope {
    pub service_instance: Incarnation,
    pub scope_id: Sha256Digest,
    pub index_id: IndexId,
    pub roots: BTreeSet<SourceRootId>,
    pub selector_digest: Sha256Digest,
}

/// Loopback policy revision changes on every setting change. Owner-private
/// authorization comes from verified native scope and ignores that setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkAccess {
    OwnerPrivate,
    BrowserTitles,
    BrowserDetail {
        reference: WorkReadRef,
    },
    Loopback {
        full_text: bool,
        policy_revision: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrailCursorContext {
    pub scope: CursorScope,
    pub disclosure: Capture,
    pub session_id: super::WorkbenchId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrailCursorBinding {
    pub context: TrailCursorContext,
    pub examined_sequence: u64,
    pub high_water_sequence: u64,
}

impl TrailCursorBinding {
    /// Compare only after authenticating the serialized binding.
    pub fn resume(&self, current: &TrailCursorContext) -> Result<(u64, u64), ReadRefusal> {
        if self.context != *current
            || self.examined_sequence > self.high_water_sequence
            || self.high_water_sequence > MAX_JSON_INTEGER
        {
            return Err(ReadRefusal::CursorExpired);
        }
        Ok((self.examined_sequence, self.high_water_sequence))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkCursorContext {
    pub scope: CursorScope,
    pub disclosure: WorkAccess,
    pub root_record: WorkReadRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkCursorBinding {
    pub context: WorkCursorContext,
    pub next_reference_offset: u32,
}

impl WorkCursorBinding {
    /// Compare against freshly admitted scope and policy before any data leaves.
    pub fn resume(&self, current: &WorkCursorContext) -> Result<u32, ReadRefusal> {
        if self.context != *current {
            return Err(ReadRefusal::CursorExpired);
        }
        Ok(self.next_reference_offset)
    }
}

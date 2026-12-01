// SPDX-License-Identifier: Apache-2.0
//! Optional neutral witnesses for a failure-link experiment.

use super::{HookEventKind, MAX_FIELD_BYTES, MAX_OBSERVED_LINES, ToolKind};
use crate::identity::Sha256Digest;
use serde::{Deserialize, Serialize};

pub const MAX_EDIT_RANGES: usize = 8;

/// One inclusive one-based range of inserted or replacement lines in the
/// completed editor response. Digests are over individual line contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditedRange {
    pub path: String,
    pub first_line: u32,
    pub line_sha256: Vec<Sha256Digest>,
}

impl EditedRange {
    pub fn last_line(&self) -> Option<u32> {
        let offset = u32::try_from(self.line_sha256.len()).ok()?.checked_sub(1)?;
        self.first_line.checked_add(offset)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FailureLinkEvidence {
    Edit { ranges: Vec<EditedRange> },
    CommandStart { invocation_id: Sha256Digest },
}

impl FailureLinkEvidence {
    pub(super) fn valid(&self, event: &HookEventKind) -> bool {
        match (self, event) {
            (
                Self::Edit { ranges },
                HookEventKind::PostToolUse {
                    tool: ToolKind::Edit,
                    paths,
                },
            ) => {
                !ranges.is_empty()
                    && ranges.len() <= MAX_EDIT_RANGES
                    && ranges.iter().all(|range| {
                        !range.path.is_empty()
                            && range.path.len() <= MAX_FIELD_BYTES
                            && !range.path.chars().any(char::is_control)
                            && paths.contains(&range.path)
                            && range.first_line > 0
                            && range.last_line().is_some()
                            && range.line_sha256.len() <= MAX_OBSERVED_LINES
                    })
                    && ranges
                        .iter()
                        .map(|range| range.line_sha256.len())
                        .sum::<usize>()
                        <= MAX_OBSERVED_LINES
            }
            (
                Self::CommandStart { .. },
                HookEventKind::PreToolUse {
                    tool: ToolKind::Other,
                    paths,
                },
            ) => paths.is_empty(),
            _ => false,
        }
    }
}

// SPDX-License-Identifier: Apache-2.0
//! The global settings snapshot held by an admitted coordinator turn.

use super::{CHILD_CAUTION, CHILD_LIMIT, SettingsDocument, child_caution_matches};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchChildPolicy {
    pub settings_revision: String,
    pub initial_child_count: u32,
    pub child_limit: u32,
    pub caution_accepted_for: u32,
}

impl SettingsDocument {
    /// Resource and caution settings come from this single global revision.
    pub fn workbench_child_policy(&self) -> Result<WorkbenchChildPolicy, &'static str> {
        const UNAVAILABLE: &str = "workbench_settings_unavailable";
        if !self.section.is_empty() || self.revision.is_empty() {
            return Err(UNAVAILABLE);
        }
        let read = |key: &str| {
            let mut matches = self.entries.iter().filter(|entry| entry.key == key);
            let entry = matches.next().ok_or(UNAVAILABLE)?;
            if !entry.global_only || matches.next().is_some() {
                return Err(UNAVAILABLE);
            }
            let value = entry.value.as_u64().ok_or(UNAVAILABLE)?;
            u32::try_from(value).map_err(|_| UNAVAILABLE)
        };
        let child_limit = read(CHILD_LIMIT)?;
        let caution_accepted_for = read(CHILD_CAUTION)?;
        if child_limit == 0 {
            return Err(UNAVAILABLE);
        }
        if !child_caution_matches(u64::from(child_limit), u64::from(caution_accepted_for))
            || self.problems.iter().any(|problem| {
                problem.section.is_empty()
                    && problem.code == "workbench_child_limit_caution_required"
            })
        {
            return Err("workbench_child_limit_caution_required");
        }
        if self.problems.iter().any(|problem| {
            problem.section.is_empty()
                && matches!(problem.key.as_str(), "" | CHILD_LIMIT | CHILD_CAUTION)
        }) {
            return Err(UNAVAILABLE);
        }
        Ok(WorkbenchChildPolicy {
            settings_revision: self.revision.clone(),
            initial_child_count: 0,
            child_limit,
            caution_accepted_for,
        })
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Instance-local disclosure generation for the AgentSettings value.

use airk_core::workbench_records::{MAX_JSON_INTEGER, reads::WorkAccess};
use anyhow::{Context, Result};

pub const WARNING: &str =
    "Local programs running as you can read saved records when full text is enabled.";

#[derive(Default)]
pub(super) struct Policy {
    full_text: bool,
    revision: u64,
}

impl Policy {
    pub(super) fn observe(&mut self, full_text: bool) -> Result<WorkAccess> {
        if self.full_text != full_text {
            self.revision = self
                .revision
                .checked_add(1)
                .filter(|revision| *revision <= MAX_JSON_INTEGER)
                .context("Workbench policy revision exhausted")?;
            self.full_text = full_text;
        }
        Ok(WorkAccess::Loopback {
            full_text,
            policy_revision: self.revision,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_loopback_policy() -> Result<()> {
        let mut policy = Policy::default();
        for (full_text, policy_revision) in
            [(false, 0), (true, 1), (true, 1), (false, 2), (true, 3)]
        {
            assert_eq!(
                policy.observe(full_text)?,
                WorkAccess::Loopback {
                    full_text,
                    policy_revision
                }
            );
        }
        Ok(())
    }
}

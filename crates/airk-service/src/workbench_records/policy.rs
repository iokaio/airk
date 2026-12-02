// SPDX-License-Identifier: Apache-2.0
//! Owner-private loopback policy, separate from the Workbench SQLite layout.

use airk_core::workbench_records::{MAX_JSON_INTEGER, reads::WorkAccess};
use airk_ipc::private_record::{read_private_at, write_private_at};
use airk_process::directory::OpenedDirectory;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const WARNING: &str =
    "Local programs running as you can read saved records when full text is enabled.";
const POLICY: &str = "loopback-policy-1.json";
const MAX_BYTES: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Version {
    #[default]
    #[serde(rename = "airk.workbench.read-policy/1")]
    V1,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: Version,
    full_text: bool,
    revision: u64,
}

impl Policy {
    pub(super) fn access(self) -> WorkAccess {
        WorkAccess::Loopback {
            full_text: self.full_text,
            policy_revision: self.revision,
        }
    }
}

pub(super) fn read(control: &Path) -> Result<Policy> {
    let Some(directory) = super::admit(control)?.open_workbench(false)? else {
        return Ok(Policy::default());
    };
    load(&directory)
}

fn load(directory: &OpenedDirectory) -> Result<Policy> {
    let Some(bytes) = read_private_at(directory, POLICY, MAX_BYTES)? else {
        return Ok(Policy::default());
    };
    let policy: Policy = serde_json::from_slice(&bytes)?;
    ensure!(
        policy.revision <= MAX_JSON_INTEGER,
        "invalid Workbench policy revision"
    );
    Ok(policy)
}

/// The read owner serializes these updates with public result construction.
pub(super) fn set(control: &Path, enabled: bool) -> Result<Policy> {
    let admission = super::admit(control)?;
    let Some(directory) = admission.open_workbench(enabled)? else {
        return Ok(Policy::default());
    };
    let mut policy = load(&directory)?;
    if policy.full_text != enabled {
        ensure!(
            policy.revision < MAX_JSON_INTEGER,
            "Workbench policy revision exhausted"
        );
        policy.full_text = enabled;
        policy.revision += 1;
        write_private_at(
            &directory,
            POLICY,
            &serde_json::to_vec(&policy)?,
            MAX_BYTES,
            true,
        )?;
    }
    Ok(policy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_loopback_policy() {
        let expected = include_str!("policy-v1.json").trim_end();
        let policy: Policy = serde_json::from_str(expected).unwrap();
        assert_eq!(serde_json::to_string(&policy).unwrap(), expected);
        assert_eq!(
            policy.access(),
            WorkAccess::Loopback {
                full_text: true,
                policy_revision: 1
            }
        );
        assert_eq!(
            Policy::default().access(),
            WorkAccess::Loopback {
                full_text: false,
                policy_revision: 0
            }
        );
        assert!(serde_json::from_str::<Policy>(&expected.replace("/1", "/2")).is_err());
    }
}

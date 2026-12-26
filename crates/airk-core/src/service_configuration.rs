// SPDX-License-Identifier: Apache-2.0
//! Trusted project desired-state work. Payloads contain bounded configuration
//! and exact file selectors; source text never enters control IPC.
use crate::{
    extraction::IndexDetail,
    generated_files::GeneratedFilesChoices,
    identity::{Incarnation, Sha256Digest},
    index_catalog::DenyId,
    source_policy::{PolicyChange, SizeRule, SourcePolicy},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub const MAX_CONFIGURATION_BYTES: usize = 16_384;

/// A project configuration draft as a client reads or builds it (the
/// `configure --file` JSON); the service prepares it into a
/// [`ProjectConfiguration`] with its pinned inputs (contracts M9).
// M9 carries the draft inside `ControlMethod`, which is `Clone`.
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum ConfigurationDraft {
    Unregister,
    PrepareDerivedCleanup,
    DeleteDerived {
        preview: crate::identity::Sha256Digest,
    },
    Detail {
        level: crate::extraction::IndexDetail,
    },
    RetainedProfile {
        target: crate::retention::RetainedProfile,
    },
    AddRoot {
        alias: String,
        path: std::path::PathBuf,
    },
    RemoveRoot {
        alias: String,
    },
    ExtractionPolicy {
        path: std::path::PathBuf,
    },
    ScanLimits {
        path: std::path::PathBuf,
    },
    ResetScanLimits,
    QuotaPolicy {
        path: std::path::PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputFile {
    pub path: String,
    pub sha256: Sha256Digest,
}
impl InputFile {
    pub fn validate(&self) -> Result<()> {
        path(&self.path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectConfiguration {
    Unregister,
    PrepareDerivedCleanup,
    DeleteDerived {
        preview: Sha256Digest,
    },
    Detail {
        level: IndexDetail,
    },
    RetainedProfile {
        review: Box<crate::retention::RetentionMigrationReview>,
    },
    AddRoot {
        alias: String,
        path: String,
    },
    RemoveRoot {
        alias: String,
    },
    /// Constructed only from an accepted native catalog policy receipt. Public
    /// configuration admission must refuse this operation without that receipt.
    ApplySourcePolicy {
        policy: Box<SourcePolicy>,
        operation_id: Incarnation,
    },
    ExtractionPolicy {
        input: InputFile,
    },
    ScanLimits {
        input: InputFile,
    },
    ResetScanLimits,
    QuotaPolicy {
        input: InputFile,
        expected_policy_digest: Sha256Digest,
    },
}
fn path(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty() && value.len() <= 4096 && !value.chars().any(char::is_control),
        "invalid configuration input path"
    );
    Ok(())
}
fn alias(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte)),
        "invalid source root alias"
    );
    Ok(())
}
impl ProjectConfiguration {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::ExtractionPolicy { input }
            | Self::ScanLimits { input }
            | Self::QuotaPolicy { input, .. } => input.validate()?,
            Self::RetainedProfile { review } => review.validate()?,
            Self::AddRoot {
                alias: name,
                path: value,
            } => {
                alias(name)?;
                path(value)?;
            }
            Self::RemoveRoot { alias: name } => alias(name)?,
            Self::ApplySourcePolicy { policy, .. } => policy.validate()?,
            Self::Unregister
            | Self::PrepareDerivedCleanup
            | Self::DeleteDerived { .. }
            | Self::Detail { .. }
            | Self::ResetScanLimits => {}
        }
        ensure!(
            serde_json::to_vec(self)?.len() <= MAX_CONFIGURATION_BYTES,
            "project configuration exceeds job budget"
        );
        Ok(())
    }
    pub fn is_derived_cleanup(&self) -> bool {
        matches!(
            self,
            Self::PrepareDerivedCleanup | Self::DeleteDerived { .. }
        )
    }
    /// Classifies already-admitted work for pause controls. This grants no
    /// admission, native ownership, phase transition, funding or source access.
    pub fn runs_while_paused(&self) -> bool {
        self.is_derived_cleanup()
            || matches!(self, Self::Unregister | Self::ApplySourcePolicy { .. })
    }
    pub fn requests_source_pass(&self) -> bool {
        if let Self::RetainedProfile { review } = self {
            return review.requires_publication();
        }
        matches!(
            self,
            Self::Detail { .. }
                | Self::ExtractionPolicy { .. }
                | Self::ScanLimits { .. }
                | Self::ResetScanLimits
                | Self::AddRoot { .. }
                | Self::RemoveRoot { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigurationRequest {
    /// Only the scalar index detail preference may defer inspection to their fenced owner.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prepare: bool,
    pub incarnation: Incarnation,
    pub settings: Sha256Digest,
    pub configuration: ProjectConfiguration,
}
impl ConfigurationRequest {
    pub fn validate(&self) -> Result<()> {
        self.configuration.validate()?;
        ensure!(
            !self.prepare || matches!(self.configuration, ProjectConfiguration::Detail { .. }),
            "deferred preparation is limited to scalar indexing preferences"
        );
        ensure!(
            serde_json::to_vec(self)?.len() <= MAX_CONFIGURATION_BYTES,
            "project configuration request exceeds job budget"
        );
        Ok(())
    }
}

/// The accepting native service stamps its own engine identity. A later runtime
/// must fail old queued configuration rather than reinterpret accepted work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigurationWork {
    pub engine: Sha256Digest,
    pub request: ConfigurationRequest,
}

/// Whether one job can still carry `policy` with `folders` left out as well, and
/// with `generated_files` if the rule is turned on in the same change.
/// The error names what does not fit. The result takes the place of the size
/// exclusions that it covers, as in the change itself.
pub fn exclusions_for_size_fit(
    policy: &SourcePolicy,
    folders: &[crate::size_exclusions::OversizedFolder],
    generated_files: Option<&GeneratedFilesChoices>,
) -> Result<()> {
    let rules = folders.iter().enumerate().map(|(position, folder)| {
        let root = policy
            .roots
            .iter()
            .find(|root| root.canonical_path == folder.source)
            .context("the folder to leave out has no source folder")?;
        // Not the ID of the later rule, only one of the same length.
        let mut id = [255; 16];
        id[..8].copy_from_slice(&(position as u64).to_be_bytes());
        Ok(SizeRule {
            rule_id: DenyId::from_identity(Incarnation::from_bytes(id)),
            source_root_id: root.id,
            path: folder.path.clone(),
            size: folder.size,
        })
    });
    let change = PolicyChange::LeaveOutForSize {
        rules: rules.collect::<Result<_>>()?,
        generated_files: generated_files.cloned(),
    };
    policy_fits(policy.preview_change(policy.identity()?, change)?.after)
}

/// Whether one job can carry `policy`.
pub fn policy_fits(policy: SourcePolicy) -> Result<()> {
    let ids = |byte| Incarnation::from_bytes([byte; 16]);
    let digest = Sha256Digest::from_bytes([255; 32]);
    let work = ConfigurationWork {
        engine: digest,
        request: ConfigurationRequest {
            prepare: false,
            incarnation: ids(255),
            settings: digest,
            configuration: ProjectConfiguration::ApplySourcePolicy {
                policy: Box::new(policy),
                operation_id: ids(254),
            },
        },
    };
    work.request.validate()?;
    crate::index_catalog::encoded_size(&work, MAX_CONFIGURATION_BYTES)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configuration_bounds_file_selectors_without_accepting_raw_inputs() -> Result<()> {
        let file = InputFile {
            path: "/explicit/input.json".into(),
            sha256: Sha256Digest::from_bytes([1; 32]),
        };
        let input = ProjectConfiguration::ScanLimits { input: file };
        input.validate()?;
        let mut value = serde_json::to_value(input)?;
        value["input_text"] = "Private input must never enter control IPC".into();
        assert!(serde_json::from_value::<ProjectConfiguration>(value).is_err());
        assert!(
            ProjectConfiguration::AddRoot {
                alias: "../escape".into(),
                path: "/source".into()
            }
            .validate()
            .is_err()
        );
        assert!(
            ProjectConfiguration::RemoveRoot {
                alias: "root\0".into()
            }
            .validate()
            .is_err()
        );
        Ok(())
    }
}

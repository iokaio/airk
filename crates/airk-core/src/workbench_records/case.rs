// SPDX-License-Identifier: Apache-2.0
//! Native declarations and execution observations for foreground case witnesses.
use super::{Checked, SourceLocator, nullable, nullable_schema, require};
use crate::{
    identity::Sha256Digest,
    index_catalog::{IndexId, QueryProjectId, SourceRootId, relative_path},
    service::WindowScopeSelection,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CASE_BUILD_LIMIT: u64 = 256 * 1024 * 1024;
pub const CASE_FIXTURE_LIMIT: u64 = 1024 * 1024;
pub const CASE_OUTPUT_LIMIT: u64 = 8 * 1024 * 1024;
pub const CASE_OUTPUT_BUDGET: u64 = 128 * 1024 * 1024;
pub const CASE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
pub const MANUSCRIPT_DOCX: &str = "manuscript_docx";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseBuild {
    pub source_root_id: SourceRootId,
    pub relative_path: String,
    pub artifact_sha256: Sha256Digest,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub declared_revision: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CaseExpectation {
    Present,
    Absent,
}

impl CaseExpectation {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Absent => "absent",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaseLiteral {
    pub expect: CaseExpectation,
    pub literal: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseRequiredCheck {
    pub expect: CaseExpectation,
    pub literal_sha256: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseSelection {
    pub project_id: QueryProjectId,
    pub build: CaseBuild,
    pub fixture: SourceLocator,
    pub format: String,
    pub assertions: [CaseRequiredCheck; 2],
}

impl CaseSelection {
    pub fn validate(&self, index: IndexId) -> Checked<()> {
        self.fixture.validate(index)?;
        require(relative_path(&self.build.relative_path, false).is_ok())?;
        require(
            self.build
                .declared_revision
                .as_ref()
                .is_none_or(|label| safe_parameter(label))
                && self.fixture.content_sha256.is_some()
                && self.fixture.lines.is_none()
                && self.format == MANUSCRIPT_DOCX
                && self.assertions[0].expect == CaseExpectation::Present
                && self.assertions[1].expect == CaseExpectation::Absent
                && self.assertions[0].literal_sha256 != self.assertions[1].literal_sha256,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaseRunDeclaration {
    pub selection: WindowScopeSelection,
    pub index_id: IndexId,
    pub project_id: QueryProjectId,
    pub build: CaseBuild,
    pub fixture: SourceLocator,
    pub format: String,
    pub assertions: [CaseLiteral; 2],
}

impl CaseRunDeclaration {
    pub fn reviewed_case(&self) -> Checked<CaseSelection> {
        require(
            self.assertions
                .iter()
                .all(|check| safe_parameter(&check.literal)),
        )?;
        let reviewed = CaseSelection {
            project_id: self.project_id,
            build: self.build.clone(),
            fixture: self.fixture.clone(),
            format: self.format.clone(),
            assertions: self.assertions.each_ref().map(|check| CaseRequiredCheck {
                expect: check.expect,
                literal_sha256: Sha256Digest::from_bytes(
                    Sha256::digest(check.literal.as_bytes()).into(),
                ),
            }),
        };
        reviewed.validate(self.index_id)?;
        Ok(reviewed)
    }
}

fn safe_parameter(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaseObservation {
    pub build_sha256: Sha256Digest,
    pub fixture_sha256: Sha256Digest,
    pub output_sha256: Sha256Digest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CaseRefusal {
    OutOfScope,
    Stale,
    CustodyUnavailable,
    NoWitnessedRun,
    BuildMismatch,
    FixtureChanged,
    FormatMismatch,
    AssertionsMismatch,
    OutputNotFromRun,
    AssertionFailed,
}

impl CaseRefusal {
    pub const fn code(self) -> &'static str {
        match self {
            Self::OutOfScope => "out_of_scope",
            Self::Stale => "stale",
            Self::CustodyUnavailable => "custody_unavailable",
            Self::NoWitnessedRun => "no_witnessed_run",
            Self::BuildMismatch => "build_mismatch",
            Self::FixtureChanged => "fixture_changed",
            Self::FormatMismatch => "format_mismatch",
            Self::AssertionsMismatch => "assertions_mismatch",
            Self::OutputNotFromRun => "output_not_from_run",
            Self::AssertionFailed => "assertion_failed",
        }
    }
}

impl std::fmt::Display for CaseRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for CaseRefusal {}

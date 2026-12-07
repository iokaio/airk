// SPDX-License-Identifier: Apache-2.0
//! Native declarations and execution observations for foreground case witnesses.
use super::{Checked, SourceLocator, nullable, nullable_schema, require};
use crate::{
    identity::Sha256Digest,
    index_catalog::{IndexId, QueryProjectId, SourceRootId, relative_path},
    scope_records::WindowScopeSelection,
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
    #[schemars(with = "String")]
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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseOutput {
    pub locator: String,
    pub content_sha256: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseAssertion {
    pub check_id: Sha256Digest,
    pub expect: CaseExpectation,
    pub literal_sha256: Sha256Digest,
    pub outcome: super::AssertionOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseWitness {
    #[schemars(with = "String")]
    pub project_id: QueryProjectId,
    pub case_id: Sha256Digest,
    pub build: CaseBuild,
    pub fixture: SourceLocator,
    pub format: String,
    pub output: CaseOutput,
    pub exit_code: u32,
    pub assertions: [CaseAssertion; 2],
}

impl CaseSelection {
    pub fn case_id(&self) -> Sha256Digest {
        use crate::identity::framed_digest;
        let fields = [
            self.project_id.to_string(),
            self.fixture.index_id.to_string(),
            self.build.source_root_id.to_string(),
            self.build.relative_path.clone(),
            self.build.artifact_sha256.to_string(),
            self.build.declared_revision.clone().unwrap_or_default(),
            self.fixture.source_root_id.to_string(),
            self.fixture.publication.to_string(),
            self.fixture.source_relative_path.clone(),
            self.fixture
                .content_sha256
                .map(|sha| sha.to_string())
                .unwrap_or_default(),
            self.format.clone(),
            self.assertions[0].expect.as_str().to_owned(),
            self.assertions[0].literal_sha256.to_string(),
            self.assertions[1].expect.as_str().to_owned(),
            self.assertions[1].literal_sha256.to_string(),
        ];
        framed_digest(
            b"airk.workbench.case/1",
            &fields.each_ref().map(|field| field.as_bytes()),
        )
    }
}

impl CaseWitness {
    pub fn new(
        run: super::WorkbenchId,
        case: CaseSelection,
        hash: Sha256Digest,
        results: [super::AssertionOutcome; 2],
    ) -> Checked<Self> {
        case.validate(case.fixture.index_id)?;
        let case_id = case.case_id();
        let output = CaseOutput {
            locator: output_locator(run),
            content_sha256: hash,
        };
        let assertions = std::array::from_fn(|index| {
            let required = &case.assertions[index];
            let outcome = results[index];
            CaseAssertion {
                check_id: check_id(case_id, run, &output, required, outcome),
                expect: required.expect,
                literal_sha256: required.literal_sha256,
                outcome,
            }
        });
        Ok(Self {
            project_id: case.project_id,
            case_id,
            build: case.build,
            fixture: case.fixture,
            format: case.format,
            output,
            exit_code: 0,
            assertions,
        })
    }

    pub fn selection(&self) -> CaseSelection {
        CaseSelection {
            project_id: self.project_id,
            build: self.build.clone(),
            fixture: self.fixture.clone(),
            format: self.format.clone(),
            assertions: self.assertions.each_ref().map(|check| CaseRequiredCheck {
                expect: check.expect,
                literal_sha256: check.literal_sha256,
            }),
        }
    }

    pub fn validate(&self, run: super::WorkbenchId, index: IndexId) -> Checked<()> {
        let case = self.selection();
        case.validate(index)?;
        require(
            self.case_id == case.case_id()
                && self.exit_code == 0
                && self.output.locator == output_locator(run)
                && self
                    .assertions
                    .iter()
                    .zip(&case.assertions)
                    .all(|(check, required)| {
                        check.check_id
                            == check_id(self.case_id, run, &self.output, required, check.outcome)
                    }),
        )
    }
}

fn output_locator(run: super::WorkbenchId) -> String {
    format!("case-outputs/{run}/output.docx")
}

fn check_id(
    case: Sha256Digest,
    run: super::WorkbenchId,
    output: &CaseOutput,
    check: &CaseRequiredCheck,
    outcome: super::AssertionOutcome,
) -> Sha256Digest {
    crate::identity::framed_digest(
        b"airk.workbench.case-check/1",
        &[
            case.to_string().as_bytes(),
            run.to_string().as_bytes(),
            output.locator.as_bytes(),
            output.content_sha256.to_string().as_bytes(),
            check.expect.as_str().as_bytes(),
            check.literal_sha256.to_string().as_bytes(),
            match outcome {
                super::AssertionOutcome::Passed => b"passed",
                super::AssertionOutcome::Failed => b"failed",
            },
        ],
    )
}

pub fn case_evidence_id(
    index: IndexId,
    decision: super::WorkbenchId,
    run: super::WorkbenchId,
) -> Checked<super::WorkbenchId> {
    let digest = crate::identity::framed_digest(
        b"airk.workbench.case-evidence/1",
        &[
            index.to_string().as_bytes(),
            decision.to_string().as_bytes(),
            run.to_string().as_bytes(),
        ],
    );
    let mut id = [0; 16];
    id.copy_from_slice(&digest.as_bytes()[..16]);
    crate::identity::Incarnation::from_bytes(id).try_into()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum CaseAvailability {
    Qualified,
    Unavailable { reason: CaseRefusal },
}

impl From<Result<(), CaseRefusal>> for CaseAvailability {
    fn from(status: Result<(), CaseRefusal>) -> Self {
        match status {
            Ok(()) => Self::Qualified,
            Err(reason) => Self::Unavailable { reason },
        }
    }
}

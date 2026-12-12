// SPDX-License-Identifier: Apache-2.0
//! Portable inputs for explicitly saved Workbench searches and read plans.

use super::{Capture, Checked, RecordClass, WorkbenchId, nullable, nullable_schema, require};
use crate::workbench::{Budgets, MAX_OUTPUT_BYTES, Output, READ_PLAN_TOOLS, Step};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::identity::Sha256Digest;

const MAX_RECIPE_BYTES: usize = 24 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecipeMutation {
    SaveQuery {
        id: WorkbenchId,
        recipe: SavedQuery,
    },
    SaveReadPlan {
        id: WorkbenchId,
        recipe: ReusableReadPlan,
    },
    PreviewRemoval {
        id: WorkbenchId,
        class: RecordClass,
    },
    Remove {
        id: WorkbenchId,
        class: RecordClass,
        expected_snapshot: Sha256Digest,
    },
    ExportRecord {
        id: WorkbenchId,
        class: RecordClass,
        expected_snapshot: Sha256Digest,
    },
    ExportClasses {
        classes: Vec<RecordClass>,
    },
    PreviewBundle {
        bundle: String,
        classes: Vec<RecordClass>,
    },
    ApplyBundle {
        bundle: String,
        review: crate::identity::Incarnation,
    },
}
const MAX_QUERY_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SavedSearchMode {
    Lexical,
    Vector,
    Hybrid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SavedEvidenceKind {
    Code,
    Document,
    Configuration,
    Unknown,
}

/// The portable search form. Absence preserves native configured defaults.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavedQueryInputs {
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<SavedSearchMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_path_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_kind: Option<SavedEvidenceKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_chunks: Option<bool>,
}

/// The caller's inputs for fresh preparation of a bounded native plan.
/// Preparation adds the current publication and scope under the native owner.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReusableReadPlanInputs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    #[serde(flatten)]
    pub verification: crate::verification::VerificationControls,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_scope: Option<crate::verification::VerificationScope>,
    pub path_prefix: String,
    pub steps: Vec<Step>,
    pub budgets: Budgets,
    pub output: Output,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavedQuery {
    pub title: String,
    pub capture: Capture,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<SavedQueryInputs>")]
    pub inputs: Option<SavedQueryInputs>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReusableReadPlan {
    pub title: String,
    pub capture: Capture,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<ReusableReadPlanInputs>")]
    pub inputs: Option<ReusableReadPlanInputs>,
}

impl SavedQuery {
    pub(super) fn project(&mut self, capture: Capture) {
        self.capture = capture;
        if capture == Capture::Outline {
            self.inputs = None;
        }
    }

    pub(super) fn validate(&self) -> Checked<()> {
        validate_capture(&self.title, self.capture, &self.inputs)?;
        if let Some(input) = &self.inputs {
            require(
                !input.query.trim().is_empty()
                    && input.query.len() <= MAX_QUERY_BYTES
                    && !input.query.contains('\0')
                    && input
                        .language
                        .as_ref()
                        .is_none_or(|value| valid_title(value))
                    && input.path_prefix.as_deref().is_none_or(valid_prefix)
                    && input
                        .exclude_path_prefix
                        .as_deref()
                        .is_none_or(valid_prefix)
                    && input.limit.is_none_or(|limit| (1..=100).contains(&limit))
                    && input
                        .max_bytes
                        .is_none_or(|bytes| (1..=65_536).contains(&bytes)),
            )?;
        }
        Ok(())
    }
}

impl ReusableReadPlan {
    pub(super) fn project(&mut self, capture: Capture) {
        self.capture = capture;
        if capture == Capture::Outline {
            self.inputs = None;
        }
    }

    pub(super) fn validate(&self) -> Checked<()> {
        validate_capture(&self.title, self.capture, &self.inputs)?;
        if let Some(input) = &self.inputs {
            input.validate()?;
        }
        Ok(())
    }
}

impl ReusableReadPlanInputs {
    fn validate(&self) -> Checked<()> {
        let budgets = &self.budgets;
        require(
            self.tier.as_deref().is_none_or(|tier| {
                matches!(tier, "workflow_guide" | "recipe" | "command" | "parsed")
            }) && self.verification.resolve().is_ok()
                && valid_prefix(&self.path_prefix)
                && (1..=6).contains(&self.steps.len())
                && (1..=12).contains(&budgets.calls)
                && (1..=12).contains(&budgets.fanout)
                && (1..=30).contains(&budgets.seconds)
                && (1024..=MAX_OUTPUT_BYTES).contains(&budgets.max_bytes)
                && (1024..=MAX_OUTPUT_BYTES).contains(&self.output.max_bytes)
                && matches!(self.output.view.as_str(), "raw" | "evidence"),
        )?;
        let mut prior = BTreeSet::new();
        for step in &self.steps {
            require(
                !step.id.is_empty()
                    && step.id.len() <= 32
                    && step
                        .id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                    && !prior.contains(&step.id)
                    && READ_PLAN_TOOLS.contains(&step.tool.as_str())
                    && step.bind.len() <= 1
                    && step
                        .bind
                        .iter()
                        .all(|binding| prior.contains(&binding.from))
                    && step.args.keys().all(|key| {
                        !matches!(
                            key.as_str(),
                            "revision"
                                | "origin_publication"
                                | "known_hash"
                                | "if_evidence"
                                | "cursor"
                                | "index_ids"
                                | "project_ids"
                                | "member_availability"
                                | "scope_identity"
                                | "index_id"
                                | "project_id"
                                | "source_root_id"
                                | "root_scope"
                        ) && !key.starts_with("__airk_")
                    })
                    && step.args.values().all(|value| {
                        !value.is_object()
                            && value.as_array().is_none_or(|items| {
                                items
                                    .iter()
                                    .all(|item| !item.is_object() && !item.is_array())
                            })
                    })
                    && ["name", "symbol"].iter().all(|key| {
                        step.args
                            .get(*key)
                            .and_then(serde_json::Value::as_str)
                            .is_none_or(|value| !crate::workbench::revision_bound_symbol(value))
                    }),
            )?;
            prior.insert(step.id.clone());
        }
        Ok(())
    }
}

fn validate_capture<T: Serialize>(
    title: &str,
    capture: Capture,
    inputs: &Option<T>,
) -> Checked<()> {
    require(
        valid_title(title)
            && (capture == Capture::FullText) == inputs.is_some()
            && crate::index_catalog::encoded_size(inputs, MAX_RECIPE_BYTES).is_ok(),
    )
}

fn valid_title(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

fn valid_prefix(value: &str) -> bool {
    value.len() <= 4096
        && crate::index_catalog::relative_path(value.trim_end_matches('/'), true).is_ok()
        && !value.starts_with('/')
        && !value.chars().any(char::is_control)
}

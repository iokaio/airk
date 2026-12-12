// SPDX-License-Identifier: Apache-2.0
//! Inert, transport-independent bounded retrieval plan contracts.
mod conversation_scope;
pub use conversation_scope::ConversationScope;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const REQUEST_SCHEMA: &str = "airk.parse.request/1";
pub const PLAN_SCHEMA: &str = "airk.parse.plan/1";
pub const RESULT_SCHEMA: &str = "airk.workbench.result/1";
pub const CATALOG: &str = "airk.evidence-plans/1";
pub use crate::read_limits::MAX_STEP_REPORTS;
/// Hard upper bound of a plan's `output.max_bytes` (and `budgets.max_bytes`),
/// which plan validation enforces in `1024..=MAX_OUTPUT_BYTES`.
pub const MAX_OUTPUT_BYTES: usize = 524_288;

pub const READ_PLAN_TOOLS: &[&str] = &[
    "search",
    "symbols",
    "references",
    "read_file",
    "outline",
    "list_files",
    "file_info",
    "imports",
    "code_facts",
    "document_facts",
    "context",
    "relationships",
    "status",
    "diagnostics",
    "capabilities",
    "query_scope",
    "help",
];

/// A provider-qualified byte-span ID belongs to its original publication.
pub fn revision_bound_symbol(value: &str) -> bool {
    ["syntax:", "scip:", "ctags:", "lsp:"].iter().any(|prefix| {
        value
            .strip_prefix(prefix)
            .is_some_and(|tail| !tail.starts_with(':'))
    })
}

/// The MCP tool names of Parse.
pub fn is_parse_tool(tool: &str) -> bool {
    matches!(tool, "airk_parse" | "parse")
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Prepare,
    Execute,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Budgets {
    pub calls: usize,
    pub fanout: usize,
    pub seconds: u64,
    pub max_bytes: usize,
}
impl Default for Budgets {
    fn default() -> Self {
        Self {
            calls: 12,
            fanout: 12,
            seconds: 30,
            max_bytes: 524288,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Output {
    pub view: String,
    pub max_bytes: usize,
}
impl Default for Output {
    fn default() -> Self {
        Self {
            view: "raw".into(),
            max_bytes: 262144,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub arg: String,
    pub from: String,
    pub select: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub tool: String,
    #[serde(default)]
    pub args: Map<String, Value>,
    #[serde(default)]
    pub bind: Vec<Binding>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Plan {
    /// Frozen explicit combined selection; context preferences cannot widen it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_scope: Option<crate::combined_reads::QuerySelection>,
    /// Native authority identity captured at preparation, separate from evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_identity: Option<crate::identity::Sha256Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_scope: Option<crate::verification::VerificationScope>,
    #[serde(flatten)]
    pub verification: crate::verification::VerificationControls,
    pub schema: String,
    pub collection: String,
    pub path_prefix: String,
    pub publication: Option<String>,
    pub catalog: String,
    pub digest: String,
    pub tier: String,
    pub steps: Vec<Step>,
    pub budgets: Budgets,
    pub output: Output,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub id: String,
    #[serde(default)]
    pub parameters: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(flatten)]
    pub verification: crate::verification::VerificationControls,
    pub schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_detail: Option<crate::reply::ReplyDetail>,
    #[serde(default)]
    pub mode: Mode,
    pub text: Option<String>,
    pub recipe: Option<Recipe>,
    pub plan: Option<Plan>,
    #[serde(default)]
    pub path_prefix: String,
    pub budgets: Option<Budgets>,
    pub output: Option<Output>,
    pub expected_digest: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StepReport {
    pub id: String,
    pub tool: String,
    pub arguments: Value,
    pub status: String,
    pub elapsed_ms: u64,
    pub result: Option<Value>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RequiredInput {
    pub field: String,
    pub step: Option<String>,
    pub reason: String,
    pub choices: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ResultEnvelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_scope: Option<crate::combined_reads::QuerySelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_identity: Option<crate::identity::Sha256Digest>,
    /// Complete native member verification outcomes for a combined response.
    /// A single-index receipt cannot describe several collection authorities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_verification: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_observation: Option<crate::scoped_reads::ScopeObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_verification: Option<crate::verification::VerificationReceipt>,
    pub schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_detail: Option<crate::reply::ReplyDetail>,
    pub collection: String,
    pub publication: Option<String>,
    pub status: String,
    pub executed: bool,
    pub plan: Plan,
    pub requires_input: Vec<RequiredInput>,
    pub steps: Vec<StepReport>,
    pub evidence: Vec<Value>,
    pub warnings: Vec<String>,
    pub truncated: bool,
    pub completeness: Vec<String>,
    pub calls: usize,
    pub payload_bytes: usize,
}

/// Decode the one canonical request shape with precise paths for nested
/// collections before Serde's value decoder loses those locations. This adds
/// diagnostics only: semantic plan validation and budgets retain their owners.
pub fn decode_request(value: Value) -> anyhow::Result<Request> {
    use crate::read_arguments::ReadArgumentError;
    fn object<'a>(value: &'a Value, path: &str) -> anyhow::Result<&'a Map<String, Value>> {
        value.as_object().ok_or_else(|| {
            ReadArgumentError::new("invalid_arguments", path, "expected an object").into()
        })
    }
    fn array<'a>(value: &'a Value, path: &str) -> anyhow::Result<&'a Vec<Value>> {
        value.as_array().ok_or_else(|| {
            ReadArgumentError::new("invalid_arguments", path, "expected an array").into()
        })
    }
    fn shape_plan(plan: &Value) -> anyhow::Result<()> {
        let plan = object(plan, "plan")?;
        if let Some(steps) = plan.get("steps") {
            for (index, step) in array(steps, "plan.steps")?.iter().enumerate() {
                let path = format!("plan.steps[{index}]");
                let step = object(step, &path)?;
                if let Some(args) = step.get("args") {
                    object(args, &format!("{path}.args"))?;
                }
                if let Some(bind) = step.get("bind") {
                    for (index, binding) in array(bind, &format!("{path}.bind"))?.iter().enumerate()
                    {
                        let path = format!("{path}.bind[{index}]");
                        object(binding, &path)?;
                        serde_json::from_value::<Binding>(binding.clone()).map_err(|error| {
                            ReadArgumentError::new("invalid_arguments", &path, error.to_string())
                        })?;
                    }
                }
                serde_json::from_value::<Step>(Value::Object(step.clone())).map_err(|error| {
                    ReadArgumentError::new("invalid_arguments", &path, error.to_string())
                })?;
            }
        }
        if let Some(selection) = plan.get("query_scope").filter(|value| !value.is_null()) {
            let selection = object(selection, "plan.query_scope")?;
            for key in ["project_ids", "index_ids"] {
                if let Some(ids) = selection.get(key) {
                    array(ids, &format!("plan.query_scope.{key}"))?;
                }
            }
        }
        for key in ["budgets", "output"] {
            if let Some(value) = plan.get(key) {
                object(value, &format!("plan.{key}"))?;
            }
        }
        Ok(())
    }
    let fields = object(&value, "request")?;
    if let Some(plan) = fields.get("plan").filter(|value| !value.is_null()) {
        shape_plan(plan)?;
    }
    if let Some(recipe) = fields.get("recipe").filter(|value| !value.is_null()) {
        let recipe = object(recipe, "recipe")?;
        if let Some(parameters) = recipe.get("parameters") {
            object(parameters, "recipe.parameters")?;
        }
    }
    for key in ["budgets", "output"] {
        if let Some(value) = fields.get(key).filter(|value| !value.is_null()) {
            object(value, key)?;
        }
    }
    serde_json::from_value(value).map_err(|error| {
        ReadArgumentError::new("invalid_arguments", "request", error.to_string()).into()
    })
}

#[cfg(test)]
mod decode_tests;

// SPDX-License-Identifier: Apache-2.0
//! Per-connection display policy; never changes indexed evidence or work admission.
use airk_core::identity::framed_digest;
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[cfg(test)]
mod identity_tests;
use std::sync::Mutex;

/// The scoped reply ceiling of one materialized result. A Parse result follows
/// its own validated plan output allowance (`plan.output.max_bytes`, which
/// plan validation bounds by `workbench::MAX_OUTPUT_BYTES`), never below the
/// ordinary 65,536-byte frame, which also bounds every other operation.
pub fn reply_limit_for(
    operation: airk_core::usage::UsageOperation,
    logical: Option<&Value>,
) -> usize {
    let ordinary = airk_core::MAX_RESPONSE_BYTES;
    if operation != airk_core::usage::UsageOperation::Parse {
        return ordinary;
    }
    logical
        .and_then(|value| value.pointer("/plan/output/max_bytes"))
        .and_then(Value::as_u64)
        .and_then(|bytes| usize::try_from(bytes).ok())
        .map_or(ordinary, |bytes| {
            bytes
                .min(airk_core::workbench::MAX_OUTPUT_BYTES)
                .max(ordinary)
        })
}

pub(crate) const GUIDANCE: &str = "airk_find_code returns where a name or phrase is defined and used, as ranges to read. airk_related_code returns what belongs with a target or a described change: edit sites, requirements, tests, possible consumers and what is not proved; purpose=trace gives the call path. Both name the state of each cited file on disk. airk_help answers how AIRK works: pass question in plain words. Typed retries are safe; never replay uncertain work.";

/// A refusal of the evidence executor in the tool shape, with every field of
/// the typed error.
pub fn evidence_failure(error: &airk_core::evidence_read::EvidenceReadError) -> Value {
    let mut value = json!({ "error": error });
    if error.code == airk_core::service_resources::WORKER_START_EXHAUSTED {
        // The worker never started, so it never saw the query.
        value["error"]["query_submitted"] = false.into();
    }
    json!({
        "content": [{"type": "text", "text": value.to_string()}],
        "structuredContent": value,
        "isError": true,
    })
}

pub fn error_result(error: &anyhow::Error) -> rmcp::model::CallToolResult {
    typed_error_result(error).unwrap_or_else(|| {
        let raw = error.to_string();
        let mut end = raw.len().min(1024);
        while !raw.is_char_boundary(end) {
            end -= 1;
        }
        let mut body = serde_json::json!({"error":{
            "code":"read_failed","message":&raw[..end],"retryable":false
        }});
        if end < raw.len() {
            body["error"]["details_truncated"] = true.into();
            body["error"]["message_truncated"] = true.into();
        }
        let result = rmcp::model::CallToolResult::error(vec![rmcp::model::ContentBlock::text(
            body.to_string(),
        )]);
        match error.downcast_ref::<airk_core::scoped_reads::ScopeErrorObservation>() {
            Some(scope) => with_scope_observation(&scope.observation, result),
            None => result,
        }
    })
}
/// A trusted internal owner may retain a recognized typed receipt before an
/// Arc/shared error wrapper obscures the original downcast identity. There is
/// deliberately no JSON/request constructor or Deserialize implementation.
#[derive(Debug)]
pub struct PreservedReadFailure(rmcp::model::CallToolResult);
impl PreservedReadFailure {
    pub fn from_error(error: &anyhow::Error) -> Option<Self> {
        typed_error_result(error).map(Self)
    }
}
impl std::fmt::Display for PreservedReadFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("native read refused; inspect its complete typed receipt")
    }
}
impl std::error::Error for PreservedReadFailure {}

/// Preserve recognized native refusal/retry contracts at every transport boundary.
/// Unrecognized text never becomes a retry hint.
pub fn typed_error_result(error: &anyhow::Error) -> Option<rmcp::model::CallToolResult> {
    let result = match error.downcast_ref::<PreservedReadFailure>() {
        Some(preserved) => preserved.0.clone(),
        None => typed_bare_error_result(error)?,
    };
    Some(
        match error.downcast_ref::<airk_core::scoped_reads::ScopeErrorObservation>() {
            Some(scope) => with_scope_observation(&scope.observation, result),
            None => result,
        },
    )
}
pub fn scoped_error_result(
    kernel: &airk_kernel::Kernel,
    error: &anyhow::Error,
) -> rmcp::model::CallToolResult {
    let mut result = error_result(error);
    if error.is::<airk_kernel::SourcePolicyReadUnavailable>()
        && let Ok(Some(observation)) = kernel.source_policy_observation()
        && let Ok(mut wire) = serde_json::to_value(&result)
    {
        if let Some(content) = wire.get_mut("content").and_then(Value::as_array_mut) {
            for block in content {
                if let Some(text) = block.get("text").and_then(Value::as_str)
                    && let Ok(mut body) = serde_json::from_str::<Value>(text)
                    && body.is_object()
                {
                    body["source_policy"] = observation.clone();
                    block["text"] = body.to_string().into();
                }
            }
        }
        if let Ok(annotated) = serde_json::from_value(wire) {
            result = annotated;
        }
    }
    with_scope(kernel, result)
}
pub(crate) fn with_scope(
    kernel: &airk_kernel::Kernel,
    result: rmcp::model::CallToolResult,
) -> rmcp::model::CallToolResult {
    match kernel.scope_observation() {
        Some(observation) => with_scope_observation(observation, result),
        None => result,
    }
}
fn with_scope_observation(
    observation: &airk_core::scoped_reads::ScopeObservation,
    result: rmcp::model::CallToolResult,
) -> rmcp::model::CallToolResult {
    use rmcp::model::{CallToolResult, ContentBlock};
    let wanted = serde_json::json!(observation);
    let failure = |required_bytes| {
        let mut body = airk_core::scoped_reads::ScopeReplyBudget {
            required_bytes,
            maximum_bytes: airk_core::MAX_RESPONSE_BYTES,
        }
        .receipt();
        body["scope_observation"] = wanted.clone();
        CallToolResult::error(vec![ContentBlock::text(body.to_string())])
    };
    let Ok(mut wire) = serde_json::to_value(&result) else {
        return failure(airk_core::MAX_RESPONSE_BYTES + 1);
    };
    let mut foreign = false;
    if let Some(content) = wire.get_mut("content").and_then(Value::as_array_mut) {
        for block in content {
            if let Some(text) = block.get("text").and_then(Value::as_str) {
                let mut body = serde_json::from_str::<Value>(text)
                    .ok()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| serde_json::json!({"message":text}));
                if body
                    .get("scope_observation")
                    .is_some_and(|existing| existing != &wanted)
                {
                    foreign = true;
                    body = serde_json::json!({"error":airk_core::scoped_reads::ScopeReadRefused.receipt()});
                }
                body["scope_observation"] = wanted.clone();
                block["text"] = body.to_string().into();
            }
        }
    }
    if let Some(structured) = wire
        .get_mut("structuredContent")
        .filter(|value| value.is_object())
    {
        if structured
            .get("scope_observation")
            .is_some_and(|existing| existing != &wanted)
        {
            foreign = true;
            *structured =
                serde_json::json!({"error":airk_core::scoped_reads::ScopeReadRefused.receipt()});
        }
        structured["scope_observation"] = wanted.clone();
    }
    if foreign {
        wire["isError"] = true.into();
    }
    let required_bytes =
        serde_json::to_vec(&wire).map_or(usize::MAX, |bytes| bytes.len().saturating_add(2048));
    if required_bytes > airk_core::MAX_RESPONSE_BYTES {
        return failure(required_bytes);
    }
    serde_json::from_value(wire).unwrap_or_else(|_| failure(required_bytes))
}
fn typed_bare_error_result(error: &anyhow::Error) -> Option<rmcp::model::CallToolResult> {
    if let Some(refusal) = error.downcast_ref::<airk_core::readiness::IncompatibleIndex>() {
        return Some(rmcp::model::CallToolResult::structured_error(
            refusal.receipt(),
        ));
    }
    // `find_code` and `related_code` (agent_assist decision A11).
    if let Some(typed) = error.downcast_ref::<airk_core::agent_assist::tools::AgentToolError>() {
        return Some(rmcp::model::CallToolResult::error(vec![
            rmcp::model::ContentBlock::text(typed.body().to_string()),
        ]));
    }
    if let Some(advanced) = error.downcast_ref::<airk_core::scoped_reads::PublicationAdvanced>() {
        return Some(rmcp::model::CallToolResult::error(vec![
            rmcp::model::ContentBlock::text(advanced.receipt().to_string()),
        ]));
    }
    if let Some(invalid) = error.downcast_ref::<airk_core::read_arguments::ReadArgumentError>() {
        return Some(rmcp::model::CallToolResult::error(vec![
            rmcp::model::ContentBlock::text(invalid.receipt().to_string()),
        ]));
    }
    if let Some(refusal) = error.downcast_ref::<airk_kernel::SourcePolicyReadUnavailable>() {
        return Some(rmcp::model::CallToolResult::error(vec![
            rmcp::model::ContentBlock::text(refusal.receipt().to_string()),
        ]));
    }
    if let Some(budget) = error.downcast_ref::<airk_core::scoped_reads::ScopeReplyBudget>() {
        return Some(rmcp::model::CallToolResult::error(vec![
            rmcp::model::ContentBlock::text(budget.receipt().to_string()),
        ]));
    }
    if let Some(refused) = error.downcast_ref::<airk_core::evidence_read::EvidenceRefused>() {
        return Some(rmcp::model::CallToolResult::error(vec![
            rmcp::model::ContentBlock::text(
                serde_json::json!({"error":refused.error()}).to_string(),
            ),
        ]));
    }
    if let Some(refusal) = error.downcast_ref::<airk_core::scoped_reads::ScopeReadRefused>() {
        return Some(rmcp::model::CallToolResult::error(vec![
            rmcp::model::ContentBlock::text(
                serde_json::json!({"error":refusal.receipt()}).to_string(),
            ),
        ]));
    }
    if error
        .downcast_ref::<airk_core::verification::VerificationProjectionChanged>()
        .is_some()
    {
        return Some(rmcp::model::CallToolResult::error(vec![rmcp::model::ContentBlock::text(serde_json::json!({"error":{"code":"verification_projection_changed","message":error.to_string(),"retryable":false}}).to_string())]));
    }
    if error
        .downcast_ref::<airk_core::verification::VerificationReplyBudget>()
        .is_some()
    {
        return Some(rmcp::model::CallToolResult::error(vec![
            rmcp::model::ContentBlock::text(
                airk_core::verification::reply_budget_refusal().to_string(),
            ),
        ]));
    }
    let hint = airk_kernel::retrieval_retry::read_retry_hint(error)?;
    Some(rmcp::model::CallToolResult::error(vec![
        rmcp::model::ContentBlock::text(
            serde_json::to_string(&hint).expect("scalar read retry receipt"),
        ),
    ]))
}

#[derive(
    Clone, Copy, Debug, Default, Deserialize, Serialize, schemars::JsonSchema, PartialEq, Eq,
)]
#[serde(rename_all = "snake_case")]
pub enum ResponseMode {
    #[default]
    Terse,
    Full,
}
impl ResponseMode {
    pub fn from_environment() -> Self {
        Self::from_setting(std::env::var("AIRK_MCP_RESPONSE_MODE").ok().as_deref())
    }
    fn from_setting(value: Option<&str>) -> Self {
        if value == Some("full") {
            Self::Full
        } else {
            Self::Terse
        }
    }
}

pub(crate) fn fact_items(value: &mut Value, operation: airk_core::usage::UsageOperation) {
    use airk_core::usage::UsageOperation;
    if !matches!(
        operation,
        UsageOperation::CodeFacts
            | UsageOperation::DocumentFacts
            | UsageOperation::Symbols
            | UsageOperation::Imports
            | UsageOperation::Outline
            | UsageOperation::Relationships
    ) {
        return;
    }
    let Some(object) = value.as_object_mut() else {
        return;
    };
    if let Some(minimal) = object
        .remove("minimal")
        .and_then(|value| value.as_object().cloned())
    {
        object.remove("facts");
        object.remove("outline");
        object.extend(minimal);
        object.insert("representation".into(), "minimal".into());
    } else {
        let outline = object
            .remove("outline")
            .filter(|rows| rows.as_array().is_some_and(|rows| !rows.is_empty()));
        let facts = object.remove("facts");
        let relationships = object.remove("relationships");
        object.insert(
            "items".into(),
            outline
                .or(facts)
                .or(relationships)
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
pub struct ResponseArgs {
    /// Lean/Rich changes available fact projection, never retention. Reads without an alternate projection keep their existing payload. Omission preserves legacy defaults; conflicts with compact reject. Search full_chunks is independent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "reply_detail_schema")]
    pub reply_detail: Option<airk_core::reply::ReplyDetail>,
    /// Terse is the default. Full adds provenance, coverage and readiness detail within the same search scope.
    pub response_mode: Option<ResponseMode>,
    /// Include current freshness/readiness even when unchanged on this connection.
    #[serde(default)]
    pub include_status: bool,
}

fn reply_detail_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let mut values: Vec<Value> = airk_core::reply::ReplyDetail::ALL
        .into_iter()
        .map(|choice| Value::String(choice.as_str().into()))
        .collect();
    values.push(Value::Null);
    schemars::json_schema!({"type":["string","null"],"enum":values})
}

/// Evidence-only opt-in controls; metadata/help schemas do not advertise hashing.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
pub struct VerificationArgs {
    /// Report is the default: bounded dated saved-byte outcomes. Off skips source checks; require fails unless every returned file reference matches. No extraction, completeness or unsaved-buffer certification.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "airk_core::read_arguments::present_value"
    )]
    #[schemars(schema_with = "verification_mode_schema")]
    pub verification: Option<airk_core::verification::VerificationMode>,
    /// Maximum whole-source checks, 1..256; default 8.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "airk_core::read_arguments::present_value"
    )]
    #[schemars(schema_with = "verification_sources_schema")]
    pub verification_max_sources: Option<usize>,
    /// Aggregate raw-byte budget, 1..1073741824; default 16777216 (16 MiB).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "airk_core::read_arguments::present_value"
    )]
    #[schemars(schema_with = "verification_bytes_schema")]
    pub verification_max_bytes: Option<u64>,
    /// Cooperative deadline, 1..120000 ms; default 2000. Blocking filesystem calls retain capacity until they return.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "airk_core::read_arguments::present_value"
    )]
    #[schemars(schema_with = "verification_deadline_schema")]
    pub verification_deadline_ms: Option<u64>,
}

impl VerificationArgs {
    pub fn controls(self) -> airk_core::verification::VerificationControls {
        airk_core::verification::VerificationControls {
            verification: self.verification,
            verification_max_sources: self.verification_max_sources,
            verification_max_bytes: self.verification_max_bytes,
            verification_deadline_ms: self.verification_deadline_ms,
        }
    }
}

fn verification_sources_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type":"integer","minimum":1,"maximum":256,"default":8})
}
fn verification_bytes_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type":"integer","minimum":1,"maximum":1073741824,"default":16777216})
}
fn verification_deadline_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type":"integer","minimum":1,"maximum":120000,"default":2000})
}
fn verification_mode_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type":"string","enum":["off","report","require"],"default":"report"})
}

#[derive(Default)]
pub(crate) struct Session {
    scope: Option<airk_core::identity::Sha256Digest>,
    // Fixed field names and digests bound memory independently of response size.
    observed: Mutex<StatusReceipt>,
}

/// Content-free client observations carried only by the direct native adapter.
/// Digests bind actual state to its collection/incarnation; they are not evidence
/// validators, publication tokens or proof of source freshness.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatusReceipt {
    schema: StatusReceiptSchema,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read_scope: Option<airk_core::identity::Sha256Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    freshness: Option<airk_core::identity::Sha256Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discovery_readiness: Option<airk_core::identity::Sha256Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discovery_observation: Option<airk_core::identity::Sha256Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    indexing: Option<airk_core::identity::Sha256Digest>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
enum StatusReceiptSchema {
    #[default]
    #[serde(rename = "airk.status.receipt/2")]
    V2,
}

impl StatusReceipt {
    fn field(&mut self, name: &str) -> &mut Option<airk_core::identity::Sha256Digest> {
        match name {
            "freshness" => &mut self.freshness,
            "discovery_readiness" => &mut self.discovery_readiness,
            "discovery_observation" => &mut self.discovery_observation,
            "indexing" => &mut self.indexing,
            _ => unreachable!("fixed response status field"),
        }
    }
}
impl Session {
    pub(crate) fn for_scope(scope: Option<airk_core::identity::Sha256Digest>) -> Self {
        Self {
            scope,
            observed: Mutex::new(StatusReceipt {
                read_scope: scope,
                ..Default::default()
            }),
        }
    }
    pub(crate) fn receipt(&self) -> StatusReceipt {
        self.observed.lock().map(|state| *state).unwrap_or_default()
    }
    pub(crate) fn restore(&self, receipt: StatusReceipt) {
        if let Ok(mut observed) = self.observed.lock() {
            *observed = if receipt.read_scope == self.scope {
                receipt
            } else {
                StatusReceipt {
                    read_scope: self.scope,
                    ..Default::default()
                }
            };
        }
    }
    pub(crate) fn display(&self, value: &mut Value, mode: ResponseMode, include_status: bool) {
        let Some(object) = value.as_object_mut() else {
            return;
        };
        if object.contains_key("resolution")
            && let Some(evidence) = object.get_mut("evidence")
        {
            self.display(evidence, mode, include_status);
        }
        if mode == ResponseMode::Full {
            self.status(object, true);
            return;
        }
        // The full operation schemas are explicitly available in full mode.
        // Keep every other capability and verification field, including future
        // metadata. Never walk arbitrary user/evidence objects or rewrite shared
        // capability tables whose content hashes bind combined replies.
        if object.contains_key("adapters")
            && let Some(workbench) = object.get_mut("workbench").and_then(Value::as_object_mut)
            && workbench.get("catalog").is_some_and(Value::is_string)
            && workbench.get("operations").is_some_and(Value::is_object)
        {
            let operations = workbench
                .remove("operations")
                .expect("validated operation catalog");
            let names: Vec<_> = operations
                .as_object()
                .expect("validated operations")
                .keys()
                .cloned()
                .collect();
            workbench.insert("operation_names".into(), serde_json::json!(names));
            workbench.insert(
                "operation_schemas".into(),
                serde_json::json!({
                    "included":false,"reason":"terse_reply","omitted_field":"workbench.operations",
                    "request":{"response_mode":"full"}
                }),
            );
        }
        // Explicit diagnostic/capability/change tools always disclose their status.
        let explicit = explicit_status(object, include_status);
        self.status(object, explicit);
        terse_envelope(object);
    }

    fn status(&self, object: &mut Map<String, Value>, explicit: bool) {
        // Binding a status digest to the collection/incarnation prevents a new
        // project or rebuild from inheriting another observation's omission.
        let publication = [
            object.get("publication"),
            object
                .get("read")
                .and_then(|r| r.get("current_publication")),
            object.get("read").and_then(|r| r.get("publication")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.get("token").is_some());
        // A prior Terse render keeps only the exact token. Its parsed native
        // incarnation preserves the same rebuild boundary as a Full envelope.
        let incarnation = publication
            .and_then(|publication| publication.get("incarnation"))
            .cloned()
            .or_else(|| {
                publication?
                    .get("token")?
                    .as_str()?
                    .parse::<airk_core::identity::RevisionToken>()
                    .ok()
                    .map(|token| serde_json::json!(token.incarnation))
            });
        let binding = serde_json::json!([
            object
                .get("collection")
                .or_else(|| publication.and_then(|p| p.get("collection"))),
            incarnation,
        ]);
        let Ok(binding) = serde_json::to_vec(&binding) else {
            return;
        };
        let Ok(mut observed) = self.observed.lock() else {
            return;
        };
        if object.contains_key("discovery_observation") {
            if !object.contains_key("discovery_readiness") {
                observed.discovery_readiness = None;
            }
        } else if object.contains_key("discovery_readiness") {
            observed.discovery_observation = None;
        }
        for field in [
            "freshness",
            "discovery_readiness",
            "discovery_observation",
            "indexing",
        ] {
            let Some(value) = object.get(field) else {
                continue;
            };
            if field == "freshness"
                && value
                    .as_object()
                    .and_then(|state| state.get("job"))
                    .is_some_and(|job| !job.is_null())
            {
                // Decision 196: no time or progress value enters a digest, and
                // live job status is always disclosed.
                *observed.field(field) = None;
                continue;
            }
            let mut substantive = value.clone();
            if let Some(state) = substantive.as_object_mut() {
                // Observation time can vary within the same status. The date of
                // a current index is the check itself, so a new one is news.
                state.remove("observed_unix_ms");
                if field == "freshness" && state.get("state") != Some(&"current".into()) {
                    state.remove("checked_unix_ms");
                }
            }
            let Ok(bytes) = serde_json::to_vec(&substantive) else {
                continue;
            };
            let digest = match self.scope {
                None => framed_digest(b"mcp-client-status-v1", &[&binding, &bytes]),
                Some(scope) => framed_digest(
                    b"mcp-client-scoped-status-v1",
                    &[&binding, &bytes, scope.as_bytes()],
                ),
            };
            let saved = observed.field(field);
            if !explicit && *saved == Some(digest) {
                object.remove(field);
            } else {
                *saved = Some(digest);
            }
        }
    }
}

fn explicit_status(object: &Map<String, Value>, include_status: bool) -> bool {
    include_status
        || object
            .get("status_detail")
            .is_some_and(|value| value == "summary")
        || diagnostic_execution(object)
        || object.contains_key("adapters")
        || object.contains_key("baseline_status")
}

pub(crate) fn terse_envelope(object: &mut Map<String, Value>) {
    // Keep detailed explicit inspection output; these are diagnostic requests.
    if diagnostic_execution(object) || object.contains_key("adapters") {
        return;
    }
    object.remove("generation");
    publication_once(object);
    if let Some(indexing) = object.get_mut("indexing").and_then(Value::as_object_mut) {
        // The selected indexing level remains; its static explanation is in
        // capabilities/Full. Do not erase arbitrary failure or coverage fields.
        indexing.remove("note");
    }
    share_provenance(object);
}

fn diagnostic_execution(object: &Map<String, Value>) -> bool {
    object.get("execution").is_some_and(|execution| {
        // Search execution is a per-read observation, not an explicit runtime
        // diagnostic. Keep that observation while applying normal Terse rules
        // to the rest of a search response.
        !(object.contains_key("hits")
            && execution.get("requested_mode").is_some()
            && execution.get("served_mode").is_some())
    })
}

fn publication_once(object: &mut Map<String, Value>) {
    let token = object
        .get("publication")
        .and_then(|p| p.get("token"))
        .cloned()
        .or_else(|| {
            object
                .get("read")
                .and_then(|r| r.get("current_publication"))
                .and_then(|p| p.get("token"))
                .cloned()
        })
        .or_else(|| {
            object
                .get("read")
                .and_then(|r| r.get("publication"))
                .and_then(|p| p.get("token"))
                .cloned()
        });
    let Some(token) = token else { return };
    object.insert("publication".into(), serde_json::json!({"token":token}));
    if let Some(read) = object.get_mut("read").and_then(Value::as_object_mut) {
        for field in ["publication", "current_publication"] {
            if let Some(envelope) = read.get_mut(field) {
                if envelope.get("token") == Some(&token) {
                    *envelope = serde_json::json!({"ref":"publication"});
                } else if let Some(token) = envelope.get("token").cloned() {
                    *envelope = serde_json::json!({"token":token});
                }
            }
        }
    }
    // Changes retain a separate baseline token; matching endpoints reference the
    // single current token instead of repeating it. Full restores envelopes.
    for field in ["to", "from", "current"] {
        if object.get(field) == Some(&token) {
            object.insert(field.into(), serde_json::json!({"ref":"publication"}));
        }
    }
}

fn share_provenance(object: &mut Map<String, Value>) {
    let mut table = Vec::<Value>::new();
    for key in ["facts", "outline", "relationships", "items"] {
        if let Some(items) = object.get_mut(key).and_then(Value::as_array_mut) {
            for item in items {
                let Some(record) = item.as_object_mut() else {
                    continue;
                };
                if let Some(code) = record.get_mut("code").and_then(Value::as_object_mut) {
                    share_record(code, &mut table);
                }
                share_record(record, &mut table);
            }
        }
    }
    if !table.is_empty() {
        object.insert("provenance".into(), table.into());
    }
}
fn share_record(record: &mut Map<String, Value>, table: &mut Vec<Value>) {
    let descriptor: Map<String, Value> = ["producer", "producer_version", "coverage"]
        .into_iter()
        .filter_map(|key| record.get(key).cloned().map(|value| (key.into(), value)))
        .collect();
    if descriptor.is_empty() {
        return;
    }
    let descriptor = Value::Object(descriptor);
    let index = match table.iter().position(|value| value == &descriptor) {
        Some(index) => index,
        None if table.len() < 64 => {
            table.push(descriptor);
            table.len() - 1
        }
        // Rare heterogeneous pages retain their original provenance when the
        // finite shared table fills. Evidence distinctions must not disappear.
        None => return,
    };
    for key in ["producer", "producer_version", "coverage"] {
        record.remove(key);
    }
    record.insert("provenance".into(), index.into());
}

pub fn success(value: Value) -> Value {
    json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value,"isError":false})
}
pub fn failure(code: &str, message: &str) -> Value {
    let value = json!({"error":{"code":code,"message":message}});
    json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value,"isError":true})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_reply_ceiling_follows_its_plan_output_within_the_validated_bound() {
        use airk_core::usage::UsageOperation;
        let plan = |bytes: u64| serde_json::json!({"plan":{"output":{"max_bytes":bytes}}});
        for (bytes, expected) in [
            (262_144, 262_144),
            (524_288, 524_288),
            (1_048_576, 524_288),
            (4_096, 65_536),
            (65_536, 65_536),
        ] {
            assert_eq!(
                reply_limit_for(UsageOperation::Parse, Some(&plan(bytes))),
                expected
            );
        }
        assert_eq!(reply_limit_for(UsageOperation::Parse, None), 65_536);
        assert_eq!(
            reply_limit_for(UsageOperation::Parse, Some(&serde_json::json!({}))),
            65_536
        );
        // Ordinary reads retain their ceiling even when they contain a plan field.
        for operation in [UsageOperation::Search, UsageOperation::CodeFacts] {
            assert_eq!(reply_limit_for(operation, Some(&plan(262_144))), 65_536);
        }
        assert_eq!(airk_core::service::query_reply_frame("airk_search"), 65_536);
        for tool in ["airk_parse", "parse"] {
            assert_eq!(
                airk_core::service::query_reply_frame(tool),
                airk_core::workbench::MAX_OUTPUT_BYTES + 16_384
            );
        }
    }
    #[test]
    fn structured_retry_is_an_error_without_fabricated_evidence() {
        let error =
            anyhow::anyhow!("read admission").context(airk_kernel::CurrentGateContention::Applying);
        let result = error_result(&error);
        assert_eq!(result.is_error, Some(true));
        let body: Value = serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap();
        assert_eq!(body["retryable"], true);
        assert_eq!(body["action"], "repeat_same_request");
        assert_eq!(body["retry_after_ms"], 25);
        assert!(body.get("publication").is_none() && body.get("items").is_none());
        let ordinary = error_result(&anyhow::anyhow!("current revision expired"));
        assert_eq!(
            serde_json::from_str::<Value>(&ordinary.content[0].as_text().unwrap().text).unwrap(),
            serde_json::json!({"error":{"code":"read_failed","message":"current revision expired","retryable":false}})
        );
        assert_eq!(ordinary.is_error, Some(true));
    }
    fn response() -> Value {
        serde_json::json!({"collection":"one", "publication":{"incarnation":"a","token":"exact-token"},
            "freshness":{"state":"unknown","reason":"watch_gap","checked_unix_ms":1},
            "discovery_readiness":{"state":"partial","failure":null,"committed_artifacts":1},
            "facts":[{"name":"call","code":{"basis":"syntax","target":"x.work","producer":"tree-sitter","producer_version":"1","coverage":"candidate"}}]})
    }
    #[test]
    fn default_override_and_status_memory_are_client_local() {
        assert_eq!(ResponseMode::from_setting(None), ResponseMode::Terse);
        assert_eq!(
            ResponseMode::from_setting(Some("unknown")),
            ResponseMode::Terse
        );
        assert_eq!(ResponseMode::from_setting(Some("full")), ResponseMode::Full);
        let first = Session::default();
        let second = Session::default();
        let mut value = response();
        first.display(&mut value, ResponseMode::Terse, false);
        assert!(value.get("freshness").is_some());
        let mut later = response();
        later["freshness"]["checked_unix_ms"] = 999.into();
        first.display(&mut later, ResponseMode::Terse, false);
        assert!(later.get("freshness").is_none());
        assert!(later.get("discovery_readiness").is_none());
        for checked in [10, 11] {
            let mut current = response();
            current["freshness"] = serde_json::json!({"state":"current","checked_unix_ms":checked});
            first.display(&mut current, ResponseMode::Terse, false);
            assert_eq!(current["freshness"]["checked_unix_ms"], checked);
        }
        let mut other = response();
        second.display(&mut other, ResponseMode::Terse, false);
        assert!(other.get("freshness").is_some());
        let mut failure = response();
        failure["discovery_readiness"]["failure"] = "new failure".into();
        first.display(&mut failure, ResponseMode::Terse, false);
        assert_eq!(failure["discovery_readiness"]["failure"], "new failure");
        let mut requested = response();
        first.display(&mut requested, ResponseMode::Terse, true);
        assert!(requested.get("freshness").is_some());
        let mut full = response();
        first.display(&mut full, ResponseMode::Full, false);
        assert_eq!(full, response());
    }

    #[test]
    fn reconnect_receipt_is_finite_and_rebuild_or_failure_cannot_reuse_an_old_observation() {
        let original = Session::default();
        let mut first = response();
        original.display(&mut first, ResponseMode::Terse, false);
        let receipt = original.receipt();
        assert!(serde_json::to_vec(&receipt).unwrap().len() <= 1024);
        assert!(
            serde_json::from_value::<StatusReceipt>(serde_json::json!({"unknown":"metadata"}))
                .is_err()
        );
        let renewed = Session::default();
        renewed.restore(receipt);
        let mut same = response();
        renewed.display(&mut same, ResponseMode::Terse, false);
        assert!(same.get("freshness").is_none());
        let mut rebuilt = response();
        rebuilt["publication"]["incarnation"] = "b".into();
        renewed.display(&mut rebuilt, ResponseMode::Terse, false);
        assert!(rebuilt.get("freshness").is_some());
        renewed.restore(receipt);
        let mut failed = response();
        failed["discovery_readiness"]["failure"] = "new failure after renewal".into();
        renewed.display(&mut failed, ResponseMode::Terse, false);
        assert_eq!(
            failed["discovery_readiness"]["failure"],
            "new failure after renewal"
        );
    }

    #[test]
    fn renewed_loss_of_observation_is_visible_after_full_restores_readiness() {
        let session = Session::default();
        let unknown = serde_json::json!({"collection":"one","publication":{"incarnation":"a","token":"exact-token"},"discovery_observation":"unavailable_after_read"});
        let mut initial = unknown.clone();
        session.display(&mut initial, ResponseMode::Terse, false);
        assert!(initial.get("discovery_observation").is_some());
        let mut known = response();
        session.display(&mut known, ResponseMode::Full, false);
        let mut lost = unknown;
        session.display(&mut lost, ResponseMode::Terse, false);
        assert!(lost.get("discovery_observation").is_some());
        let mut restored = response();
        session.display(&mut restored, ResponseMode::Terse, false);
        assert!(restored.get("discovery_readiness").is_some());
    }
    #[test]
    fn shared_provenance_preserves_candidate_and_imported_distinctions() {
        let mut value = response();
        value["facts"].as_array_mut().unwrap().push(serde_json::json!({"code":{"basis":"imported","producer":"scip","producer_version":"2","coverage":"assertion"}}));
        Session::default().display(&mut value, ResponseMode::Terse, false);
        assert_eq!(value["facts"][0]["code"]["basis"], "syntax");
        assert_eq!(value["facts"][0]["code"]["target"], "x.work");
        assert_eq!(value["facts"][1]["code"]["basis"], "imported");
        assert_eq!(value["provenance"][0]["coverage"], "candidate");
        assert_eq!(value["provenance"][1]["producer"], "scip");
    }

    #[test]
    fn conditional_reply_sends_each_exact_token_once_without_changing_validators() {
        let mut value = serde_json::json!({"read":{"validator":"exact-evidence","status":"not_modified",
            "publication":{"token":"current-token","generation":7},
            "current_publication":{"token":"current-token","generation":7}}});
        Session::default().display(&mut value, ResponseMode::Terse, false);
        assert_eq!(
            serde_json::to_string(&value)
                .unwrap()
                .matches("current-token")
                .count(),
            1
        );
        assert_eq!(value["read"]["validator"], "exact-evidence");
        assert_eq!(value["read"]["status"], "not_modified");
        assert_eq!(value["read"]["publication"]["ref"], "publication");
    }

    #[test]
    fn repeated_provenance_is_smaller_and_full_preserves_complete_payload() {
        let mut full = response();
        let item = full["facts"][0].clone();
        full["facts"] = vec![item; 12].into();
        let before = serde_json::to_vec(&full).unwrap().len();
        let mut terse = full.clone();
        Session::default().display(&mut terse, ResponseMode::Terse, false);
        let after = serde_json::to_vec(&terse).unwrap().len();
        assert!(after < before * 3 / 4, "fixture bytes: {before} -> {after}");
        let original = full.clone();
        Session::default().display(&mut full, ResponseMode::Full, false);
        assert_eq!(full, original);
    }

    #[test]
    fn conditional_file_family_rows_and_unknown_fields_survive_display_modes() {
        let report = serde_json::json!({"schema":"airk.profile-families/1","families":airk_core::profile_families::Family::ALL.map(|family|serde_json::json!({"family":family,"support":"unknown","retention":"selected","reply_inclusion":"omitted"})),"future_native_field":{"complete":true}});
        for mode in [ResponseMode::Terse, ResponseMode::Full] {
            for detail in [
                None,
                Some(airk_core::reply::ReplyDetail::Lean),
                Some(airk_core::reply::ReplyDetail::Rich),
            ] {
                let mut value = serde_json::json!({"read":{"status":"content"},"content":{"path":"api/policy.md","profile_families":report}});
                airk_core::reply::ReplyDetail::annotate(&mut value, detail);
                Session::default().display(&mut value, mode, false);
                assert_eq!(value["content"]["profile_families"], report);
            }
        }
    }
    #[test]
    fn terse_capabilities_disclose_catalog_summary_and_full_restores_every_schema() {
        let catalog = airk_kernel::workbench::operation_catalog();
        let original = serde_json::json!({"adapters":[{"id":"rust","future_adapter":true}],
            "workbench":catalog,"future_native_capability":{"kept":true},
            "source_verification":{"schema":"future","sources":[{"path":"large.rs","whole_source_checked":true}]}});
        let mut terse = original.clone();
        Session::default().display(&mut terse, ResponseMode::Terse, false);
        assert!(terse["workbench"].get("operations").is_none());
        assert_eq!(
            terse["workbench"]["operation_schemas"]["omitted_field"],
            "workbench.operations"
        );
        assert_eq!(
            terse["workbench"]["operation_schemas"]["request"]["response_mode"],
            "full"
        );
        assert_eq!(
            terse["workbench"]["operation_names"]
                .as_array()
                .unwrap()
                .len(),
            catalog["operations"].as_object().unwrap().len()
        );
        assert_eq!(terse["adapters"], original["adapters"]);
        assert_eq!(
            terse["source_verification"],
            original["source_verification"]
        );
        assert_eq!(
            terse["future_native_capability"],
            original["future_native_capability"]
        );
        assert!(
            serde_json::to_vec(&terse).unwrap().len()
                < serde_json::to_vec(&original).unwrap().len() / 2
        );
        let mut full = original.clone();
        Session::default().display(&mut full, ResponseMode::Full, false);
        assert_eq!(full, original);
        let mut evidence = serde_json::json!({"workbench":catalog,"user_content":"unchanged"});
        let before = evidence.clone();
        Session::default().display(&mut evidence, ResponseMode::Terse, false);
        assert_eq!(
            evidence, before,
            "only the canonical capabilities envelope is summarized"
        );
    }

    #[test]
    fn live_job_freshness_never_hashes_progress_or_time_and_always_discloses() {
        let base_reply = |processed: u64, elapsed_ms: u64, idle_ms: u64, stalled: bool| {
            serde_json::json!({
                "collection": "col",
                "publication": {"token": "rev-1"},
                "freshness": {
                    "describes": "folder",
                    "state": "unknown",
                    "reason": "evidence_unavailable",
                    "checked_unix_ms": 1_700_000_000_000u64 + elapsed_ms,
                    "job": {
                        "job_id": "11".repeat(32),
                        "kind": "configure",
                        "phase": "preparing",
                        "activity": "applying_exclusion",
                        "processed": processed,
                        "total": 100,
                        "elapsed_ms": elapsed_ms,
                        "unpaused_idle_ms": idle_ms,
                        "stalled": stalled
                    }
                }
            })
        };

        for scope in [
            None,
            Some(airk_core::identity::Sha256Digest::from_bytes([7; 32])),
        ] {
            for mode in [ResponseMode::Terse, ResponseMode::Full] {
                let session = Session::for_scope(scope);
                // First seed an idle freshness digest so we also prove a live job invalidates it.
                let mut idle = serde_json::json!({
                    "collection": "col",
                    "publication": {"token": "rev-1"},
                    "freshness": {
                        "describes": "folder",
                        "state": "current",
                        "checked_unix_ms": 1_700_000_000_000u64
                    }
                });
                session.display(&mut idle, mode, false);
                assert!(
                    session.observed.lock().unwrap().freshness.is_some(),
                    "idle freshness should record a receipt"
                );

                // Live job calls with changing clocks, stall state, and counts must never enter
                // any digest (Decision 196 / S2) and must always keep `freshness` visible.
                for (processed, elapsed_ms, idle_ms, stalled) in [
                    (10, 5_000, 1_000, false),
                    (10, 45_000, 40_000, false),
                    (10, 45_000, 40_000, false),
                    (32, 60_000, 0, true),
                ] {
                    let mut reply = base_reply(processed, elapsed_ms, idle_ms, stalled);
                    session.display(&mut reply, mode, false);
                    assert!(
                        session.observed.lock().unwrap().freshness.is_none(),
                        "live-job freshness must not record progress/time in omission digest (scope={scope:?}, mode={mode:?})"
                    );
                    assert!(
                        reply.get("freshness").is_some(),
                        "live-job freshness must remain visible (scope={scope:?}, mode={mode:?})"
                    );
                }
            }
        }
    }
}

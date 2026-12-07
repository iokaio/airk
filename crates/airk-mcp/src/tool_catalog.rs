// SPDX-License-Identifier: Apache-2.0
//! Shared native schema and selector decorators for advertised tools and admission.
use airk_core::agent_assist::settings;
use rmcp::model::{CallToolResult, Tool};
use serde_json::{Value, json};
use std::sync::Arc;

/// The reserved argument that carries the connection's configured scope
/// from its `X-AIRK-Scope` header to the service. The bridge sets it from the
/// header and drops any value a caller sends.
pub const CONFIGURED_SCOPE: &str = "configured_scope";

pub(crate) const UI_NAMES: &[(&str, &str)] = &[
    ("draft_search", "airk_explorer_suggest_search"),
    ("draft_strategy", "airk_explorer_suggest_strategy"),
    ("draft_plan", "airk_explorer_suggest_plan"),
    ("list_templates", "airk_explorer_templates_list"),
    ("get_template", "airk_explorer_template_get"),
    ("validate_draft", "airk_explorer_validate_draft"),
    ("proposal_status", "airk_explorer_proposal_status"),
    ("get_handoff", "airk_explorer_handoff_get"),
];

type ToolSetting = (&'static str, fn(&settings::AssistSettings) -> bool);

fn tool_setting(operation: &str) -> Option<ToolSetting> {
    Some(match operation {
        "session_map" => ("tools.map.enabled", |settings| settings.tools_map_enabled),
        "covering_tests" => ("tools.coveringTests.enabled", |settings| {
            settings.tools_covering_tests_enabled
        }),
        "related_code" => ("tools.related.enabled", |settings| {
            settings.tools_related_enabled
        }),
        _ => return None,
    })
}

pub(crate) fn tool_availability_refusal(
    tool: &str,
    settings: impl FnOnce() -> Arc<settings::AssistSettings>,
) -> Option<CallToolResult> {
    let operation = airk_core::tool_names::operation(tool);
    let (key, enabled) = tool_setting(operation)?;
    let settings = settings();
    (!enabled(&settings)).then(|| {
        CallToolResult::structured_error(json!({"error": {
            "code": "tool_disabled",
            "message": format!("{operation} requires {key} to be enabled in agent settings."),
            "retryable": false,
        }}))
    })
}

pub(crate) fn native_tools() -> Vec<Tool> {
    static TOOLS: std::sync::OnceLock<Vec<Tool>> = std::sync::OnceLock::new();
    TOOLS.get_or_init(build_tools).clone()
}

// Exact bundled definitions only; per-session projects/admission/runtime state stays outside.
pub(super) fn build_tools() -> Vec<Tool> {
    let mut tools = crate::AirkServer::shared_tool_router().list_all();
    for tool in &mut tools {
        if let Some((key, _)) = tool_setting(airk_core::tool_names::operation(&tool.name))
            && let Some(description) = &mut tool.description
        {
            *description = format!("Requires {key} in agent settings. {description}").into();
        }
    }
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
}

fn project_schema() -> Value {
    json!({"type":"string","pattern":"^[0-9a-f]{64}$","description":"Configured project binding. Needed only when this connection has several and no default; the projects operation lists them."})
}
/// Scope selectors an agent never needs (user decision, 27 November 2026):
/// a call reads its connection's own scope, so MCP leaves these out of the
/// schemas it advertises. The CLI catalog keeps them.
const CONNECTION_SCOPE_FIELDS: [&str; 8] = [
    "project",
    "project_ids",
    "index_ids",
    "index_set_ids",
    "workspace",
    "member_availability",
    "origin_publication",
    CONFIGURED_SCOPE,
];

/// The schema an MCP agent sees: the tool without connection-scope selectors.
/// Apply transport-only schema decoration to the root and the closed argument
/// objects referenced by a union. Nested payload objects keep their own schema.
pub(crate) fn argument_objects(
    schema: &mut serde_json::Map<String, Value>,
    mut decorate: impl FnMut(&mut serde_json::Map<String, Value>),
) {
    decorate(schema);
    let branches: Vec<_> = schema
        .get("anyOf")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|branch| branch.get("$ref")?.as_str()?.strip_prefix("#/$defs/"))
        .map(str::to_owned)
        .collect();
    if let Some(definitions) = schema.get_mut("$defs").and_then(Value::as_object_mut) {
        for branch in branches {
            if let Some(object) = definitions.get_mut(&branch).and_then(Value::as_object_mut) {
                decorate(object);
            }
        }
    }
}

/// Project a backend tool name onto the public MCP surface.
pub(crate) fn public_mcp_name(name: &str) -> Option<&str> {
    use airk_core::tool_names::{MCP_TOOLS, mcp_name, public_name_of_native};

    let projected = mcp_name(public_name_of_native(name).unwrap_or(name));
    MCP_TOOLS.contains(&projected).then_some(projected)
}

pub(crate) fn public_mcp_tool(mut tool: Tool) -> Option<Tool> {
    tool.name = public_mcp_name(&tool.name)?.to_owned().into();
    Some(agent_view(tool))
}

pub(crate) fn agent_view(mut tool: Tool) -> Tool {
    argument_objects(Arc::make_mut(&mut tool.input_schema), hide_connection_scope);
    tool
}

fn hide_connection_scope(schema: &mut serde_json::Map<String, Value>) {
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        for field in CONNECTION_SCOPE_FIELDS {
            properties.remove(field);
        }
    }
    if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|field| !CONNECTION_SCOPE_FIELDS.iter().any(|scope| field == scope));
    }
    if let Some(dependent) = schema
        .get_mut("dependentRequired")
        .and_then(Value::as_object_mut)
    {
        dependent.retain(|field, _| !CONNECTION_SCOPE_FIELDS.contains(&field.as_str()));
        if dependent.is_empty() {
            schema.remove("dependentRequired");
        }
    }
}

pub(crate) fn scoped_tool(mut tool: Tool) -> Tool {
    let schema = Arc::make_mut(&mut tool.input_schema);
    schema.entry("properties").or_insert_with(|| json!({}))["project"] = project_schema();
    tool
}
/// U107: the per-index count selector of a multi-index read tool (one
/// that takes `limit`).
pub fn limit_per_index_schema() -> Value {
    json!({"type":"integer","minimum":1,"maximum":100,"description":"Results each selected index returns, exactly; results stay grouped by index in members. limit becomes the overall cap and defaults to the number of indexes x limit_per_index; refused (combined_limit_per_index_too_large) when that exceeds limit or 100. Byte, deadline and verification budgets stay shared evenly across indexes. Omit to split limit evenly."})
}

pub(crate) fn combined_tool(mut tool: Tool) -> Tool {
    let schema = Arc::make_mut(&mut tool.input_schema);
    let properties = schema.entry("properties").or_insert_with(|| json!({}));
    // A selected combined session cannot switch into a legacy binding.
    properties
        .as_object_mut()
        .expect("tool properties")
        .remove("project");
    properties["project_ids"] = json!({"type":"array","items":{"type":"string","pattern":"^prj_[0-9a-f]{32}$"},"minItems":1,"maxItems":32,"uniqueItems":true,"description":"Projects to read, within this connection's reviewed grant; the query_scope operation lists them. Omit to read the whole captured selection."});
    properties["index_ids"] = json!({"type":"array","items":{"type":"string","pattern":"^idx_[0-9a-f]{32}$"},"minItems":1,"maxItems":32,"uniqueItems":true,"description":"Optional explicit index subset of the selected Projects. Qualified follow-up reads require one originating index."});
    if airk_core::combined_reads::agent_evidence::AgentCodeOperation::from_tool(&tool.name)
        .is_some()
    {
        properties["limit"] = json!({"type":"integer","minimum":1,"maximum":100,"description":"Combined primary evidence location budget."});
        properties["max_bytes"] = json!({"type":"integer","minimum":1,"maximum":65536,"description":"Combined canonical evidence and typed location byte budget."});
    }
    if properties.get("limit").is_some() {
        properties["limit_per_index"] = limit_per_index_schema();
    }
    properties["member_availability"] = json!({"type":"string","enum":["report","require"],"default":"report","description":"Report retains usable data and complete member failures. Require returns non-success if any selected member cannot answer; independent of saved-source verification."});
    if !matches!(
        tool.name.as_ref(),
        "help" | "airk_help" | "parse" | "airk_parse"
    ) {
        properties["origin_publication"] = json!({"type":"string","minLength":1,"maxLength":256,"description":"Exact originating member publication token. Requires one selected index; a different member publication expires the follow-up rather than substituting newer evidence."});
    }
    if properties.get("cursor").is_some() {
        properties["cursor"] = json!({"type":"string","minLength":1,"maxLength":32768,"description":"Combined continuation bound to all selected member publications, grant/scope identity, filters, representation and shared budgets. Repeat the same request inputs; any changed member expires this cursor."});
    }
    // Keep composition keywords out of tools' root schema for clients that
    // require an object-shaped catalog; the dependent selectors remain explicit.
    schema.insert(
        "dependentRequired".into(),
        json!({
            "index_ids":["project_ids"], "member_availability":["project_ids"]
        }),
    );
    tool
}

fn public_text(value: &mut Value) {
    match value {
        Value::String(text) => {
            for (public, old) in UI_NAMES {
                *text = text.replace(old, public);
            }
            // Renamed tools first, as whole identifiers, before the generic
            // prefix strip below gives every other native tool its name.
            for (operation, public) in airk_core::tool_names::RENAMED_PUBLIC_TOOLS {
                *text = replace_diagnostic_tool(text, &format!("airk_{operation}"), public);
            }
            *text = text
                .replace("airk_explorer_ui_status", "diagnostics.explorer.ui")
                .replace("airk_explorer_help_search", "help")
                .replace("airk_explorer_help_get", "help")
                .replace("airk_", "");
        }
        Value::Array(items) => items.iter_mut().for_each(public_text),
        Value::Object(fields) => fields.values_mut().for_each(public_text),
        _ => {}
    }
}
pub(crate) fn replace_diagnostic_tool(text: &str, old: &str, public: &str) -> String {
    let identifier = |character: char| character.is_ascii_alphanumeric() || character == '_';
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;
    for (start, _) in text.match_indices(old) {
        let end = start + old.len();
        if text[..start].chars().next_back().is_some_and(identifier)
            || text[end..].chars().next().is_some_and(identifier)
        {
            continue;
        }
        result.push_str(&text[cursor..start]);
        result.push_str(public);
        cursor = end;
    }
    result.push_str(&text[cursor..]);
    result
}

fn definition(name: &str, description: &str, schema: Value, read_only: bool) -> Tool {
    serde_json::from_value(json!({"name":name,"description":description,"inputSchema":schema,
        "annotations":{"readOnlyHint":read_only,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})).expect("static tool definition")
}
pub fn unified_tools() -> Vec<Tool> {
    static TOOLS: std::sync::OnceLock<Vec<Tool>> = std::sync::OnceLock::new();
    TOOLS.get_or_init(build_unified_tools).clone()
}

// Exact bundled definitions only; per-session projects/admission/runtime state stays outside.
pub(super) fn build_unified_tools() -> Vec<Tool> {
    let mut result: Vec<Tool> = native_tools()
        .into_iter()
        .map(|tool| {
            let mut value = serde_json::to_value(tool).expect("tool serialization");
            public_text(&mut value);
            let tool: Tool = serde_json::from_value(value).expect("public native tool");
            scoped_tool(tool)
        })
        .collect();
    let legacy: Vec<Tool> = serde_json::from_str(include_str!("unified_explorer.json"))
        .expect("generated Explorer catalog");
    for (name, old) in UI_NAMES {
        let mut value = serde_json::to_value(
            legacy
                .iter()
                .find(|t| t.name == *old)
                .expect("Explorer schema"),
        )
        .unwrap();
        public_text(&mut value);
        value["name"] = json!(name);
        let tool: Tool = serde_json::from_value(value).unwrap();
        result.push(if matches!(*name, "list_templates" | "get_template") {
            tool
        } else {
            scoped_tool(tool)
        });
    }
    let variants: Vec<Value> = ["navigation", "review", "management"]
        .iter()
        .map(|kind| {
            let old = format!("airk_explorer_suggest_{kind}");
            let tool = legacy.iter().find(|t| t.name == old).unwrap();
            let mut schema = Value::Object((*tool.input_schema).clone());
            schema["title"] = json!(format!("Draft for kind={kind}"));
            public_text(&mut schema);
            schema
        })
        .collect();
    result.push(scoped_tool(definition("suggest_view", "Propose an Explorer screen for the user to open or prefill, including Review and Management guidance. Returns a proposal receipt, never source evidence. Routes such as code/outline name UI pages, not the evidence tools. The user applies the suggestion; it never runs a query, test or management action.",
        // Some assistants reject or silently omit tools with root composition.
        // Keep alternatives nested; the adapter validates the chosen kind again.
        json!({"type":"object","additionalProperties":false,"required":["kind","draft"],"properties":{"kind":{"type":"string","enum":["navigation","review","management"]},"draft":{"type":"object","description":"Use the draft schema matching kind. The editor validates that exact kind before admitting a suggestion.","anyOf":variants}}}), false)));
    result.push(definition("projects", "List only the project bindings configured for this AIRK connection and its default. Use these identifiers to scope evidence and Explorer requests; does not register or switch projects.", json!({"type":"object","additionalProperties":false,"properties":{}}), true));
    let status = result
        .iter_mut()
        .find(|t| t.name == "index_status")
        .unwrap();
    status.description = Some("Use before broad parallel retrieval, or when you need the publication token or readiness. Returns the index publication, source-update state, semantic readiness and query_concurrency, the ceiling on parallel evidence reads; a read beyond it waits or gets a typed retry. On a combined connection it reports each selected project and index. observed_unix_ms and cache_age_ms give the observation age; an unknown result means readiness was not observed in time. Does not start indexing or repair.".into());
    let help = result.iter_mut().find(|t| t.name == "help").unwrap();
    help.description = Some("Explain AIRK usage, CLI commands, tool schemas and Explorer workflows. Omit selectors for an overview; query searches bundled guidance, topic_id reads a UI/engine guide, topic reads native guidance, command reads CLI help, and tool reads a public tool schema. On MCP, tools/list gives the six callable names. The CLI and Explorer have their own operation catalog. Returns documentation, never project evidence or live health.".into());
    let schema = Arc::make_mut(&mut help.input_schema);
    schema["properties"]
        .as_object_mut()
        .unwrap()
        .remove("project");
    schema["properties"]["tool"]["description"] = json!(
        "Tool name in this catalog, such as find_code. Returns its description and input schema."
    );
    for (key, property) in [
        ("query", json!({"type":"string","maxLength":256})),
        ("topic_id", json!({"type":"string","maxLength":64})),
        (
            "detail",
            json!({"type":"string","enum":["summary","steps","full"],"description":"Explorer guidance detail; valid only with query or topic_id. Omit for native topic, command and tool help."}),
        ),
        ("area", json!({"type":"string","maxLength":32})),
        ("limit", json!({"type":"integer","minimum":1,"maximum":20})),
    ] {
        schema["properties"][key] = property;
    }
    result
}

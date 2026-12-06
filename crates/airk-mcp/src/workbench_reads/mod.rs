// SPDX-License-Identifier: Apache-2.0
//! Service-owned tool definitions. Execution belongs to the resident Workbench read owner.

use airk_core::workbench_records::reads::{
    NativeReadWorkRequest, NativeReadWorkResponse, READ_WORK_TOOL, ReadWorkRequest,
    ReadWorkResponse, TRAIL_QUERY_TOOL, TrailQuery, TrailQueryResult,
};
use rmcp::model::Tool;
use rmcp::schemars::{JsonSchema, schema_for};
use serde_json::json;

pub fn is_read(tool: &str) -> bool {
    matches!(
        airk_core::tool_names::operation(tool),
        TRAIL_QUERY_TOOL | READ_WORK_TOOL
    )
}

pub fn tools() -> [Tool; 2] {
    [
        trail_definition(),
        definition::<ReadWorkRequest, ReadWorkResponse>(
            READ_WORK_TOOL,
            "Read one retained Workbench record or list records in one admitted index and Project.",
        ),
    ]
}

pub fn owner_tools() -> [Tool; 2] {
    [
        trail_definition(),
        definition::<NativeReadWorkRequest, NativeReadWorkResponse>(
            READ_WORK_TOOL,
            "Read one retained Workbench record or browse saved records across the admitted indexes in a Project.",
        ),
    ]
}

fn trail_definition() -> Tool {
    definition::<TrailQuery, TrailQueryResult>(
        TRAIL_QUERY_TOOL,
        "Read a bounded Workbench trail with witnesses, capture, gaps and exact source revisions.",
    )
}

fn definition<A: JsonSchema, R: JsonSchema>(name: &str, description: &str) -> Tool {
    let mut input = serde_json::to_value(schema_for!(A)).expect("serialize Workbench arguments");
    let mut output = serde_json::to_value(schema_for!(R)).expect("serialize Workbench result");
    input["type"] = json!("object");
    if input.get("anyOf").is_some() {
        input["properties"] = json!({});
    }
    output["type"] = json!("object");
    serde_json::from_value(json!({
        "name": name,
        "description": description,
        "inputSchema": input,
        "outputSchema": output,
        "annotations": {"readOnlyHint": true, "idempotentHint": true, "destructiveHint": false, "openWorldHint": false},
    })).expect("static Workbench tool definition")
}

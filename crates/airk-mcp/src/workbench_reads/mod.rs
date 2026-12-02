// SPDX-License-Identifier: Apache-2.0
//! Service-owned tool definitions. Execution belongs to the resident Workbench read owner.

use airk_core::workbench_records::reads::{
    READ_WORK_TOOL, ReadWork, ReadWorkResult, TRAIL_QUERY_TOOL, TrailQuery, TrailQueryResult,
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
        definition::<TrailQuery, TrailQueryResult>(
            TRAIL_QUERY_TOOL,
            "Read a bounded Workbench trail with witnesses, capture, gaps and exact source revisions.",
        ),
        definition::<ReadWork, ReadWorkResult>(
            READ_WORK_TOOL,
            "Read a saved Workbench decision, brief, review note or evidence reference in the admitted index.",
        ),
    ]
}

fn definition<A: JsonSchema, R: JsonSchema>(name: &str, description: &str) -> Tool {
    serde_json::from_value(json!({
        "name": name,
        "description": description,
        "inputSchema": schema_for!(A),
        "outputSchema": schema_for!(R),
        "annotations": {"readOnlyHint": true, "idempotentHint": true, "destructiveHint": false, "openWorldHint": false},
    })).expect("static Workbench tool definition")
}

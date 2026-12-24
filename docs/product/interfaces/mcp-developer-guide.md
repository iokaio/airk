# AIRK MCP developer guide

AIRK serves six read-only tools over the local MCP endpoint. Clients set their
folder or group with the `X-AIRK-Scope` header or use a saved workspace
default. Use `airk mcp call --in <folder-or-group>` for a terminal tool call. The JSON
API also accepts `X-AIRK-Scope`. When scope is unavailable, ask the
user to review the default search location and Available to AI agents in Admin.
Tool arguments can narrow the configured scope. [Transport and scope](mcp.md)

| Tool | Use |
| --- | --- |
| `project_overview` | Inspect the selected folders, technologies and coverage. |
| `search` | Find indexed text, files, definitions or references. |
| `read_source` | Read an indexed path or a value returned as `ref`. Choose the relevant lines, section, slide, table, sheet or cell. |
| `map_change` | Find where to make a proposed change and what may also need attention. |
| `related_code` | Choose `callers`, `callees`, `tests`, `contracts`, `consumers` or `trace` to follow one kind of link from a known target. |
| `airk_help` | Ask about AIRK or request the schema for an advertised tool. |

Read the schema from `tools/list` on the connection or inspect it with
`airk mcp describe <tool>` before constructing arguments. The CLI, MCP and JSON
API use the same agent input contract. The CLI prints the result as `data` in
its command document. The MCP text and structured content represent the same
object. [Agent tool schemas](../../../crates/airk-core/src/agent_tools.rs) · [Agent read adapter](../../../crates/airk-service/src/service_runtime/evidence_read/agent.rs)

## Read and reuse evidence

1. Call `search` with a query such as `{"query":"authenticate","kind":"definition"}`.
2. Retain the original index, path, publication and content hash with the answer.
3. Pass the returned `ref` to `read_source`, or pass a scoped `path` with an
   explicit line range such as `{"path":"src/auth.rs","lines":"30:48"}`.
4. Repeat a paged request with the original arguments and its continuation.
   If the selection or publication changed, start a fresh read.

Observe each member's reported coverage and freshness. A member with no
published read contributes no evidence. A result describes indexed content.
Use a retry receipt only for the same request and within its reported limits.
[Combined reads](combined-reads.md)

Use the native owner command `airk index status --in <folder>` or Admin for
index status and readiness. [CLI developer guide](../../archives/product/interfaces/cli-developer-guide.md)

The earlier native catalog and its 1.8 transport examples are preserved in
`git show 816ca8cba:docs/product/interfaces/mcp-developer-guide.md`.

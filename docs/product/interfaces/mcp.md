# MCP tools

AIRK offers six read-only tools to coding agents. The service's `tools/list` response owns the request schemas.

| Tool | Use it to |
| --- | --- |
| `project_overview` | Read the structure, guidance and gaps in a folder or group. Start with `brief: true`. |
| `search` | Find names, phrases, IDs and values in indexed code and documents. |
| `read_source` | Read an indexed location or reopen an issued citation using `ref`. |
| `map_change` | Find edit sites, requirements, tests and consumers for a proposed change. |
| `related_code` | Follow a relationship, such as callers, from a known target. |
| `airk_help` | Read bundled Help, tool guidance and skills. |

## Scope and evidence

The client entry or workspace default selects the initial scope. Only folders and paths shared with agents may be read. A missing scope returns `scope_required`. To change it, follow [agent setup](../setup/agent-integration.md#select-scope-and-provision-the-actual-client). The loopback gateway checks that the caller runs under the same OS account. The endpoint takes no token and ignores the `Authorization` header. See the [agent sharing and read contract](../../../crates/airk-service/src/service_runtime/CONTRACT.md#agent-tools-t15).

Use `query` with typed search options. To run a person's expression, send `expr` in place of `query`, match, kind and result filters. Scope and page controls apply either way. Search expressions are a preview, and their syntax may change. Ask `airk_help` for `search-expressions`.

Keep each citation with its original location, indexed revision and coverage. If a bounded reply returns a continuation, send it with the same selection. Partial coverage cannot establish that a match is absent. An indexed citation reports what the index saw. Use [`airk verify`](../../cli-reference.md#airk-verify) to check saved files when that distinction matters. See the [HTTP read contract](../../../crates/airk-mcp/src/remote/CONTRACT.md).

## Check access from an MCP client

If you only have MCP, call `project_overview` with `brief: true` to see whether the current selection returns indexed evidence. Report any refusal or coverage gap as returned. If you get `scope_required`, ask the owner to set a starting folder or group. If the index is unavailable or still building, ask the owner to check it in Admin. A tool list alone cannot show index readiness.

If only some folders in a group answer, report the gap with the results. A read that starts while AIRK saves a change to folders or access can return a retry hint. Follow that hint. If an HTTP reply ends during the save, discard the incomplete reply and start a fresh read in the same session.

## Call tools without a coding agent

Run `echo '{"query":"orchard"}' | airk mcp call search --input - --in folder:Trip` against a shared test folder in a POSIX shell or PowerShell 7. Use an issued citation in a `read_source` request to reopen a result. This exercises the agent-tool adapter. It does not test discovery in a third-party client. For owner readiness, publication and retry details, use `airk index status --in folder:Trip` or Admin. [CLI syntax](../../cli-reference.md#airk-mcp-call)

[Earlier no-agent procedures](../../archives/product/interfaces/mcp.md#call-tools-without-a-coding-agent) describe AIRK 1.5 through 1.9.

<a id="remembered-evidence-and-conditional-reads"></a>

## Earlier catalogs and protocols

The [archive](../../archives/product/interfaces/mcp.md#remembered-evidence-and-conditional-reads) covers remembered evidence, retired tools and earlier transports. For 1.10, use the six schemas and the [current citation guidance](#scope-and-evidence).

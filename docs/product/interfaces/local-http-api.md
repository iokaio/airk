# Local HTTP API

AIRK serves scoped evidence over plain HTTP on IPv4 loopback. MCP and the raw JSON tool routes expose the same [six agent tools](mcp.md). Discover the current endpoint with `airk mcp status`. If the preferred port was taken, use the allocated one shown by the command. The literal address is `127.0.0.1`.

## Obtain the endpoint

Run `airk mcp status --json` for a machine-readable response. Use `airk mcp connect <client> --in <folder-or-group>` to review writing the URL and the starting scope to a client entry. See [Agent setup](../setup/agent-integration.md).

## What still guards the API

MCP and the JSON tool routes require the listener's exact Host, a same-account loopback peer and a request without a browser Origin. AIRK ignores the Authorization header on these routes. Agent reads are limited by folder sharing and path exceptions.

Admin uses separate browser admission. `airk open admin` opens the browser through AIRK's sign-in flow. Keep the Admin credential out of tool requests. For exact checks and browser credential handling, see the [Admin plane contract](../../../crates/airk-https/src/admin_plane/CONTRACT.md#local-access).

## Upgrading from an HTTPS build

Replacing an owned HTTPS installation uses the
[clean reinstall](../setup/service-installation.md#workbench-clean-reinstall). Setup
retires the predecessor's proven AIRK CA and TLS files in the user's session
under their original ownership receipt. It reports interrupted or unproved
trust material for cleanup. The successor publishes its current HTTP endpoint.

For agent entries still pointing to the old endpoint, open **Agent setup**. Remove the proved AIRK entry and connect
the agent after indexing in the successor.

## Routes

All routes use the same origin as the endpoint URL.

| Method and path | Input | Response |
| --- | --- | --- |
| `GET /api/v1/tools` | None | `airk.local-api/1` catalog with the six tool names and complete input schemas |
| `POST /api/v1/tools/{name}` | `Content-Type: application/json`; body is the tool's argument object | Complete MCP tool-result JSON, including `content`, `structuredContent` and `isError` when present |
| `POST /mcp` | Standard Streamable HTTP MCP initialization/messages | MCP JSON or SSE according to the protocol |
| `GET /mcp` | Standard MCP session headers | Session SSE stream |
| `DELETE /mcp` | Standard MCP session headers | Closes that MCP session |

The raw JSON API requires no MCP initialization and accepts no `Mcp-Session-Id`.
Discover tool names from the catalog; unknown tools and mutation tools are
refused. Query parameters are unsupported. The request body is the argument
object itself, not a JSON-RPC envelope or an extra `arguments` wrapper.

Pass the folder or group in the `X-AIRK-Scope` header. Send the tool's own argument object as the body, using the input schema from the catalog. This example searches the shared Payments group:

```http
POST /api/v1/tools/search HTTP/1.1
Host: 127.0.0.1:<published-port>
Content-Type: application/json
X-AIRK-Scope: group:Payments

{"query":"service ownership","limit":5}
```

An HTTP 200 tool result can contain `isError: true`; inspect the complete result.
Preserve source locations, revision/publication identity, verification,
readiness, coverage, continuations and retry details. Follow only the returned
continuations under the same scope and budgets; never silently widen an index
subset.

## Concurrency, limits and recovery

Connections and requests are asynchronous. Multiple VS Code windows, CLI
processes and local programs share native admission and the configured evidence
capacity. Changing concurrency applies to new admissions; it does not cancel
already accepted work.

The HTTP bounds include 128 TCP connections, 128 MCP sessions overall and
eight sessions per client context (every agent shares the one local agent
session context, so the eight-session bound applies across all agents). The
request header read times out after 15 seconds. Session initialization expires
after 15 seconds and idle sessions after 300 seconds. Request bodies are
bounded to 64 KiB and complete JSON replies to 1 MiB; native tool budgets can
impose smaller limits. Output accounting remains charged while network buffers
retain bytes, and every byte written to the socket passes the connection's
delivery fence: after a catalog fence, a request deadline, a cancellation or a
policy change, no further byte of that response reaches the socket. Oversized
output fails instead of becoming a truncated result. SSE replay through
`Last-Event-ID` is unsupported.

Admission and transport failures use non-200 HTTP statuses and an
`airk.local-api-error/1` body with `error.code`, for example `host_refused`,
`origin_refused`, `cookie_on_bearer_plane`, `query_admission_busy`,
`upgrade_in_progress`, `request_body_limit` and `request_deadline_exhausted`.
Other canonical tool failures remain complete tool results. Treat a
disconnected stream as incomplete, not as an empty result.

| HTTP status | `error.code` | Phase | Effect |
| --- | --- | --- | --- |
| 429 | `query_admission_busy` | Evidence admission | No work submitted |
| 503 | `native_validation_busy` | Bounded native scope validation | No work submitted; no session state changed |

These are complete refusals. Unknown codes, delivery fences and HTTP 200
JSON-RPC/tool errors are failures, even if a payload resembles a retry hint. An
incomplete exchange or an oversized response is uncertain and is never
replayed. For a still-authorized connection, a pending folder save returns the
same retryable `catalog_admission_pending` advisory before any folder lookup.
The JSON tool endpoint uses HTTP 503 and the local API error body. An MCP
request with an ID receives HTTP 503 and a JSON-RPC error for that ID. The
advisory leaves the MCP session available for the next request. Loss of access
retires the session, including when a save is pending.

A typed native pre-admission `selection_busy` can consume one
internal retry after a 50 ms wait within the original budget.

Native catalog changes invalidate outstanding delivery tickets. Open a fresh
connection and MCP session when instructed. During an upgrade, new evidence
admissions are closed while accepted work drains. Bootstrap and private
management continue through owner-checked Windows pipes or Unix sockets; no
HTTP shutdown endpoint exists.

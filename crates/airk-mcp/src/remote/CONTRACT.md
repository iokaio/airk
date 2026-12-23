# Authenticated HTTP read sessions

Owner: `airk-mcp::remote::http` (`HttpReadService`, `BoundedSessions`). The
loopback HTTP gateway (`airk-https` `http_gateway.rs`) admits every request.
Under Workbench decision 25 it requires same-account TCP peer proof on `/mcp`
and `/api/v1/tools*` while retaining the tokenless agent session. The gateway
rejects Origin and permits `Sec-Fetch-Site` only when absent, `same-origin` or
`none`. It sends `X-Frame-Options: DENY` and `Cross-Origin-Resource-Policy: same-origin`.
The gateway
mints the transport read-attempt context and bounds each response stream with
its `OutputBody` (32 MiB output budget and 120 s ordinary deadline).

## Request decoding

The SDK rejects an oversized /mcp body with HTTP 413 before dispatch.
A body within the limit that fails JSON decoding returns HTTP 400 with an
application/json JSON-RPC error, code -32700. The response contains a
bounded parser diagnostic and omits the request ID when the SDK cannot
read it. Valid JSON that fails MCP message decoding returns HTTP 400 with
JSON-RPC code -32600. The refusal excludes the rejected body and reaches
no tool handler.

## Agent catalog

The loopback MCP and JSON tool endpoints offer `project_overview`, `search`,
`read_source`, `map_change`, `related_code` and `airk_help`. The CLI uses the same
adapter via protocol 3 `AgentTool`.
The internal `LocalTools` adapter keeps the native catalog for its in-process
duplex connection. The live `combined_reads::agent_tools` tests cover discovery,
admission and equivalent replies over the actual transports.

`search` takes either `query` with its typed options or `expr` with a
person's search expression. With `expr`, omit `match`, `kind`, `type`,
`exclude_type`, `language`, `ext` and `exclude_ext`. Scope, location,
order, detail and page controls apply to either form. An expression error
gives the byte range and a correction without repeating the expression.

## Session lease

- Sessions are bounded globally (`HttpSessionBudget`) and per credential
  (`HttpReadLimits::sessions_per_client`). A new session must finish its
  handshake within `handshake_timeout`; after that it idles out
  `idle_timeout` (300 s by default) after its last message.
- Idle expiry is this manager's lease (`expire`, `touch`), not rmcp's
  `keep_alive`, which is off: rmcp closed a session after the idle timeout
  when a read sent no messages before that timeout. Each open response stream holds an
  `InFlight` guard. A session with one never idles out; the lease is renewed
  and restarts when the last stream ends.

## SSE keep-alive

- Production streams carry rmcp's SSE comment keep-alive every 15 s
  (`SSE_KEEP_ALIVE`, rmcp's default, now named). It is produced only as the
  body is polled, so a client that stops reading applies backpressure, and
  the gateway's `OutputBody` bounds the bytes. On the real clock it adds at
  most one comment per 15 s. No production path collects a streamed body
  without a bound.
- `sse_stream` resets that timer from `std::time::Instant::now()`, while
  `tokio::time` under `start_paused` runs ahead of the real clock. After a
  paused-time jump the timer deadline is always in Tokio's past, so it fires
  in a tight loop until real time catches up. Tests that jump paused time past
  the keep-alive build the service with `HttpReadService::with_sse_keep_alive(
  .., None)` and read bodies under a byte bound.

## Fault record: idle-timeout test exhausted memory (22 November 2026)

- **Fault:** `remote::http::tests::an_answer_in_flight_keeps_its_http_session_past_the_idle_timeout`
  (added in `f5451e2a`) aborted after about 280 s with "memory allocation of
  137438953472 bytes failed" (exit 0xc0000409), alone and with
  `airk-https`. Under L2 it had passed, but only after 445 to 463 s.
- **Root cause (test only):** the 400 s paused sleep in the fixture made
  rmcp's real-clock SSE keep-alive emit pings in a tight loop for about 385 s
  of real time, and the test read the body with an unbounded `collect()`,
  whose buffer kept doubling. Production is not affected: real time keeps the
  two clocks together and the gateway bounds and back-pressures the stream.
- **Fix:** the keep-alive is a constructor parameter (`with_sse_keep_alive`,
  private); `HttpReadService::new` passes the unchanged 15 s. Tests of other
  crates get the same service without it through
  `HttpReadService::without_sse_keep_alive`, which exists only with
  `test-support`. The test turns it
  off, which also makes it the stricter case (no message at all for 400 s),
  and reads the body through `http_body_util::Limited` (64 KiB), so a
  returning ping loop fails in milliseconds instead of exhausting memory.
  The test's assertions are unchanged.
- **Evidence:** private receipts under `answer-loop\mcp-idle` (logs listed in
  `docs/history/campaigns/arbiter/answer-loop-changes.md` entry 18).

## Supported reads and delivery

The resident agent MCP endpoint admits exactly the names returned by
`tools/list`: `project_overview`, `search`, `read_source`, `map_change`,
`related_code` and `airk_help`. The service refuses any other name with
`unknown_tool`, which names the tools that exist. `/api/v1/tools/{name}` returns that same tool result with status 404.
The `X-AIRK-Scope` header reaches the service as the configured scope. The
workspace roots reach it only when that header is absent, and never as an
argument. `X-AIRK-Response-Mode` has no effect on an agent tool.
A terminal pre-query worker startup refusal retains its native code,
operator message, `retryable: false` and `query_submitted: false` in
structured content and text. When a selector was requested the same
receipt carries that unconfirmed selector.
Read context retains the original deadline and cancellation state through
stream and socket writes. Native service liveness and source-delivery
authority are checked at each applicable write.

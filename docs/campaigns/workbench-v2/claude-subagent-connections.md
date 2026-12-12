# Claude sub-agent connections for 1.9.x

Status: design for 1.9.x. In 1.9, a Claude turn refuses Workbench children
with `workbench_claude_children_unavailable`. See the
[known issue](../../history/campaigns/arbiter/knownissues.md#claude-workbench-sub-agents-are-refused-19-known-issue).

## Problem

Workbench launches Claude Code with `--safe-mode`. In Claude Code 2.1.330,
safe mode keeps only in-process `type: "sdk"` MCP servers and drops every
other configured server. The coordinator tools (`start`, `send`, `read`,
`wait`, `stop`, `list`) reach Claude through the stdio `airk-child` server
(`airk workbench child-mcp`), so a Claude coordinator never sees them. The
decision 78 evidence connection had the same fault and now travels over
Claude's control channel (`7ba424022`). The child connection needs the same
transport.

Safe mode stays. It is what keeps the user's CLAUDE.md, hooks, plugins and
other MCP servers out of a Workbench turn, and `--bare` would break OAuth
sign-in.

## Design

1. **Transport.** Declare `airk-child` as `{"type":"sdk","name":"airk-child"}`
   in the coordinator's strict MCP configuration, beside `airk-workbench`.
   The host answers its `mcp_message` control requests on the coordinator's
   own stdio pipe. The six tool schemas and the JSON-RPC projection in
   `children/mcp.rs` are reused unchanged.
2. **Authority.** Today the child gate admits a call only when the attested
   native pipe peer is a member of the coordinator's job leaf
   (`children::Supervisor::tick`, `member(&self.leaf, &call.peer)`). An SDK
   message has no pipe peer. Its provenance is the host-created stdout pipe
   of the exact coordinator process the host launched for that turn. `Call`
   gains a peer enum: `Attested(Arc<NativePeer>)` for the stdio route
   (Copilot) and `CoordinatorLink` for a message read from that turn's own
   `Link`. The supervisor admits `CoordinatorLink` only for the turn that
   owns the link. No other turn, session or process can construct it.
3. **Binding and timing.** As for evidence, child tool calls open only after
   the coordinator's init binds the vendor session and reports `airk-child`
   connected, and they close at Stop, drain or owner loss. Earlier or later
   calls get a JSON-RPC error with no data. The init check refuses the turn
   if either server is missing.
4. **Blocking calls.** `wait` can block until its deadline. One worker per
   coordinator answers messages in order, as the stdio helper does. A `wait`
   in progress does not stall the host tick. Its reply returns through the
   link's reply queue.
5. **Unchanged.** Children themselves need no `airk-child` server. Child
   limits, the saved permission level and the Full access acknowledgement
   recheck, recording under the parent registration and Stop precedence stay
   as they are. Copilot keeps the stdio route.

## Acceptance

- Native host tests run a fake Claude coordinator that drives all six tools
  over `mcp_message`. A call before the bound init, after Stop, and from a
  second turn's link each return no data.
- A test shows the second child is refused at a child limit of one.
- A Copilot security review covers the new peer kind before release.
- An installed 6A.5 run with Claude passes. After that, the picker offers
  Claude children again and the 1.9 refusal is removed.

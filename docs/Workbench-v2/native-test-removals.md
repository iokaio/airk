# Workbench native test removals

## Answer progress heartbeats

Decision 72 retired Answer and Gather Context. Commit `bf9893113` removed the
MCP progress reporter, which emitted heartbeats only for Answer. The HTTP
regression `mcp_refuses_answer_and_completes_offered_read_with_progress_token`
checks that Answer returns `UNKNOWN_TOOL` and that a public `find_code` call
with a progress token returns the complete result without progress events.
[Workbench decisions](decisions.md)

The public `/mcp` Bridge admits six advertised names and dispatches
`find_code` to the backend entry `airk_find_code`. The test fixture echoes that
backend name. The operator JSON route `POST /api/v1/tools/airk_find_code`
accepts the native name directly through its own read session.
[MCP transport contract](../../crates/airk-mcp/src/remote/CONTRACT.md)

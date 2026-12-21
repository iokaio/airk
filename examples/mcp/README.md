# MCP setup templates

MCP clients connect directly to the shared native service at
`http://127.0.0.1:<port>/mcp` (plain HTTP on the loopback address). These are format templates, not ready-to-use
connections. Obtain the actual entry from AIRK (Connect Coding Agent in the
Explorer or Admin, or `airk mcp config <client>`), or replace the URL with the
live one from `airk mcp status --json` (`data.endpoint.url`). Never assume the
preferred port 57421 is available: the live endpoint can use another port, and
it can change after a restart or upgrade.

## No token (U110)

The loopback endpoint takes no credential. An entry contains the URL, the
`X-AIRK-Response-Mode: terse` header and an optional `X-AIRK-Scope` header. AIRK writes no `Authorization` header, no
`headersHelper` / `http_headers_helper`, no `bearer_token_env_var`, no
`${input:…}` token and no connection id. AIRK recognizes its entry by URL. Any
local process of any OS user that can reach 127.0.0.1 can read every index;
the service still refuses a wrong `Host`, a browser `Origin` and the Admin
cookie on this plane.

- `native.json`: Claude Code project configuration (`.mcp.json`), retaining its
  historical filename: `{"type": "http", "url": …, "headers": {…}}`.
- `vscode.json`: VS Code / GitHub Copilot Chat `mcp.json`: `type` `http`, `url`
  and `headers`. No extension command input is needed.
- `codex.toml`: Codex configuration: literal `url` plus
  `[mcp_servers.airk.http_headers]`. Codex does not substitute environment
  variables into the URL.
- `docker.json`: Claude Code HTTP format for a client already sharing the
  container's loopback network namespace. Follow the
  [container operations guide](../../docs/operations.md#one-container-deployment)
  to fill in the live URL and index ID. The Compose service publishes no MCP
  port to the host.

## No certificate to trust

The endpoint is plain HTTP and listens only on 127.0.0.1, so a client needs no
CA bundle, certificate pin or OS trust-store entry. An older
`https://127.0.0.1:<port>/mcp` entry is legacy: regenerate it with
`airk mcp connect <client>` or replace its URL with the live one. A saved URL
alone does not prove a working connection.

## Configure the agent's scope

Set `X-AIRK-Scope` to an index or index set ID or name. Without that header,
the service can use the stored default scope for the client's workspace.
The agent's MCP tools read the configured scope or workspace default.

The JSON API examples (`../local_http_client.py`, `.cjs`, `.ps1`) read
`<control>/http-1/endpoint.json` and merge `--index` / `--set` / `--workspace`
into the operator tool arguments. These examples send no `Authorization` header.

Actual client initialization, tool discovery, scope and a cited read remain
qualification gates. Other client schemas remain compatibility blockers until
verified; do not translate these formats by guessing.

See [agent integration](../../docs/product/setup/agent-integration.md),
[local HTTP API](../../docs/product/interfaces/local-http-api.md),
[MCP tools](../../docs/product/interfaces/mcp.md) and
[service setup](../../docs/product/setup/service-project-setup.md).

# MCP setup templates

MCP clients connect directly to the shared native service at
`http://127.0.0.1:<port>/mcp` (plain HTTP on the loopback address). These are format templates, not ready-to-use
connections. Obtain the entry from **Agent setup** in browser Admin or VS Code
Management, or use `airk mcp config <client>`. To edit a template, use the
live one from `airk mcp status --json` (`data.endpoint.url`). Never assume the
preferred port 57421 is available: the live endpoint can use another port, and
it can change after a restart or upgrade.

## No token (U110)

The loopback endpoint takes no credential. An entry contains the URL and an
optional `X-AIRK-Scope` header. AIRK writes no `Authorization` header, no
`headersHelper` / `http_headers_helper`, no `bearer_token_env_var`, no
`${input:…}` token and no connection id. The service admits same-account loopback peers. Reads can reach only folders shared with agents and respect their path exceptions. The gateway refuses a wrong `Host`, a browser `Origin` or the Admin cookie.

- `native.json`: Claude Code project configuration (`.mcp.json`), retaining its
  historical filename: `{"type": "http", "url": …}`.
- `vscode.json`: VS Code / GitHub Copilot Chat `mcp.json`: `type` `http` and
  `url`. No extension command input is needed.
- `codex.toml`: Codex configuration: literal `url`. A scope goes into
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
`airk mcp connect <client> --in <folder-or-group>` or replace its URL with the live one. A saved URL
alone does not prove a working connection.

## Configure the agent's scope

Set `X-AIRK-Scope` to a folder or group name or ID. Without that header,
the service can use the stored default scope for the client's workspace.
The agent's MCP tools read the configured scope or workspace default.

The JSON API examples (`../local_http_client.py`, `.cjs`, `.ps1`) read
`<control>/http-1/endpoint.json`. Pass the folder or group with `--scope` in
Python or Node, or `-Scope` in PowerShell. The examples send it as `X-AIRK-Scope` and pass the named tool's JSON arguments in the request body.

## Search from a terminal

Run `airk search authenticate --in project-a` for a public CLI search under your owner access. To exercise the agent view, put `{"query":"authenticate"}` in `request.json` and run the following command.

~~~console
airk mcp call search --in project-a --input request.json
~~~

The agent command uses the typed `search` tool and folder sharing rules. Use `airk mcp tools` to list the current tools and `airk mcp describe search` to see its arguments. Replace old `airk tools call airk_search` invocations with the owner search or the typed agent call, depending on which access you intend.

Actual client initialization, tool discovery, scope and a cited read remain
qualification gates. Other client schemas remain compatibility blockers until
verified; do not translate these formats by guessing.

See [agent integration](../../docs/product/setup/agent-integration.md),
[local HTTP API](../../docs/product/interfaces/local-http-api.md),
[MCP tools](../../docs/product/interfaces/mcp.md) and
[service setup](../../docs/product/setup/service-project-setup.md).

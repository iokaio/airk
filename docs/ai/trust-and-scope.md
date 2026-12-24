# Trust and scope

Part of the [agent entry set](README.md). Labels: **[current]**, **[plan]**, **[historical]**, as defined there.

AIRK is a loopback-only local application for one operating system account. Its trust model is deliberately simple, and the owner accepted its limits explicitly. Quote the limits with the claims.

## The boundary

- **[current]** The service listens on loopback and uses plain HTTP. There is no AIRK certificate authority and no TLS trust step. Source: [local HTTP API](../product/interfaces/local-http-api.md), local trust plan phase C, 23 November 2026.
- **[current]** The browser and native management paths and the agent MCP endpoint have separate access checks. See the host and origin restrictions in the [local HTTP API](../product/interfaces/local-http-api.md).
- **[current]** Linux peer checks without `SO_PEERPIDFD` accept a peer only where AIRK holds independent kernel-backed custody of the process. Source: decision 46.

## What each caller is trusted with

| Caller | Credential | May read |
| --- | --- | --- |
| A coding agent on `/mcp` | None | **[current]** Evidence in the configured scope or workspace default, filtered by agent access and path exceptions. |
| `airk` and the VS Code extension | The same-user native channel | **[current]** Owner-authorized reads and management operations. |
| Browser Admin and Workbench | A browser session opened by AIRK | **[current]** Indexed evidence and browser-approved Admin operations. |

Processes running under the same OS account can request evidence from folders shared with agents once the service verifies their peer identity. Configure agent access per folder. A default scope only selects where a client starts. Sharing governs the agent routes and gives no protection against a program under the same account that reads the files directly. [Agent setup](../product/setup/agent-integration.md) · contract: [agent tools](../../crates/airk-service/src/service_runtime/CONTRACT.md#agent-tools-t15)

## Scope

- **[current]** An *index* has an immutable identity and its own source roots. An *index set* is a named selection of indexes, not a merged store. Source: [architecture guide, principles](../architecture/airk-architecture.md#principles-and-vocabulary).
- **[current]** Native commands can name a folder or group with `--in`. MCP resolves the configured scope or the client's workspace default. If neither resolves, a project call returns `scope_required`. [MCP tools](../product/interfaces/mcp.md)
- **[current]** A combined read keeps each member's publication identity and checks revocation, grant replacement, source policy and scope again before delivery. An admitted Window read pauses the idle timeout while it runs, up to its original deadline. The Window owner renews independently while calls are outstanding. Closing the Window or revoking its authority immediately blocks delivery. [Combined reads](../product/interfaces/combined-reads.md) · [design record (decision 89)](../campaigns/workbench-v2/combined-read-rework.md)
- **[current]** Permanent source exclusions are enforced natively before capture. Source: [source policy](../product/indexing/source-policy.md).
- **[current]** A folder that cannot be reached, or an online network folder that is withheld from agents, can block agent reads of other folders when AIRK cannot prove that the folders do not overlap. The owner can still search the other available folders. Source: [known issues](../releases/known-issues.md#a-disconnected-drive-or-private-network-folder-can-block-agent-reads).

## What leaves the machine

- **[current]** AIRK indexes and searches locally. Evidence an external agent reads is then handled under that client and provider's policies.
- **[current]** AIRK indexes sources read-only. Agents started by their users operate under their own file permissions.

## What AIRK writes

- **[current]** AIRK writes its own installation files, indexes and local state. After review, it can edit its own MCP entry in client settings or install optional skills. Usage stores daily call and failure counts by client label, tool and folder. [Agent setup](../product/setup/agent-integration.md) · [Usage](../product/usage/usage-reporting.md)

## Superseded models you will find in older documents

All **[historical]**. Do not report them as current.

| Older model | Replaced by |
| --- | --- |
| Per-agent tokens, credential helpers and grants | No token on `/mcp` (U110, 15 November 2026) |
| Loopback HTTPS with a local certificate authority | Plain loopback HTTP (23 November 2026) |
| Browser launch codes, CSRF tokens and page leases | Decisions 20 and 25 (2 December 2026) |
| Freshness refusals on saved evidence | Snapshot with a "may be out of date" warning (decision 69) |
| Hooks that add context to an agent | AIRK installs no hooks (1.10) |

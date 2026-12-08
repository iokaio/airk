# Trust and scope

Part of the [agent entry set](README.md). Labels: **[current]**, **[plan]**, **[historical]**, as defined there.

AIRK is a loopback-only local application for one operating system account. Its trust model is deliberately simple, and the owner accepted its limits explicitly. Quote the limits with the claims.

## The boundary

- **[current]** The service listens on loopback and uses plain HTTP. There is no AIRK certificate authority and no TLS trust step. Source: [local HTTP API](../product/interfaces/local-http-api.md), local trust plan phase C, 23 November 2026.
- **[current]** The service answers only the same operating system account (a peer check), and only requests addressed to `127.0.0.1` or `localhost` from its own pages (Host and Origin checks). Exposing the port beyond loopback is the user's responsibility. Source: [Workbench decisions](../campaigns/workbench-v2/decisions.md) 20 and 25, [local browser trust](../campaigns/workbench-v2/local-trust.md).
- **[current]** Linux peer checks without `SO_PEERPIDFD` accept a peer only where AIRK holds independent kernel-backed custody of the process. Source: decision 46.

## What each caller is trusted with

| Caller | Credential | May read |
| --- | --- | --- |
| A coding agent on `/mcp` | None. Any `Authorization` header is ignored | **[current]** Any index of the installation, when the call names a scope. Saved Workbench records by title only, unless the user turns on a full-text setting. Source: decision U110 in the [split plan](../split/split-plan.md), decision 8 |
| An agent launched by a Workbench turn | A private per-turn MCP connection | **[current]** Only the turn's approved indexes, fenced to the revision at turn start; revoked when the turn ends. Source: decision 78 |
| `airk` and the VS Code extension | A token in a user-only file, sent as a Bearer header, and the private owner channel | **[current]** Full text of indexed content and saved records. Source: decisions 21 and 25 |
| The browser Admin and Workbench | A cookie derived from that token, obtained through `airk open` | **[current]** Indexed search results as normal. Saved records by title, with full text for one record on an explicit click. Policy settings cannot be changed from the browser. Source: decisions 21 and 25 |

The accepted consequence, in the owner's terms: **any local process running as the user that can reach 127.0.0.1 can read every index.** Workspace defaults are a convenience, not an access boundary. Source: [architecture guide, section 6](../architecture/airk-architecture.md#6-scope-trust-and-isolation).

## Scope

- **[current]** An *index* has an immutable identity and its own source roots. An *index set* is a named selection of indexes, not a merged store. Source: [architecture guide, principles](../architecture/airk-architecture.md#principles-and-vocabulary).
- **[current]** Every read names its scope: `index_ids`, `index_set_ids`, or `workspace`, which resolves to the saved default for the most specific containing folder. A read with no resolvable scope is refused with `scope_required`. From the command line, a read with no scope may select the one index covering the current folder. Source: [MCP tools](../product/interfaces/mcp.md), [release 1.8.219](../releases/release-1.8.219.md).
- **[current]** A combined read keeps each member's publication identity and checks revocation, grant replacement, source policy and scope again before delivery. An admitted Window read pauses the idle timeout while it runs, up to its original deadline. The Window owner renews independently while calls are outstanding. Closing the Window or revoking its authority immediately blocks delivery. [Combined-read design (decision 89)](../campaigns/workbench-v2/combined-read-rework.md)
- **[current]** Permanent source exclusions are enforced natively before capture. Source: [source policy](../product/indexing/source-policy.md).

## What leaves the machine

- **[current]** AIRK itself sends nothing to a cloud service. Its models run locally. Source: [AGENTS.md](../../AGENTS.md), "Source and architecture".
- **[current]** When a user sends a Workbench turn, the curated evidence goes to the vendor of the agent CLI the user selected. The destination is named before the first send, and a secrets filter runs before the preview. Source: decision 3.
- **[current]** AIRK writes nothing to the workspace. An agent a user launches edits under its own permission mode. Full access is the default after the user acknowledges the risk; Grok and Antigravity ship in Full access only. Source: decisions 4, 53 and 80.

## What AIRK writes

- **[current]** Its own state, indexes and caches under per-user roots; agent configuration entries, under a retention policy, when the user connects an agent; installation files it owns. Destructive operations require proof of ownership, not a familiar path name. Source: architecture guide, "Principles and vocabulary"; [retained configuration edits](../../crates/airkctl/src/agents/config/CONTRACT.md).

## Superseded models you will find in older documents

All **[historical]**. Do not report them as current.

| Older model | Replaced by |
| --- | --- |
| Per-agent tokens, credential helpers and grants | No token on `/mcp` (U110, 15 November 2026) |
| Loopback HTTPS with a local certificate authority | Plain loopback HTTP (23 November 2026) |
| Browser launch codes, CSRF tokens and page leases | Decisions 20 and 25 (2 December 2026) |
| Freshness refusals on saved evidence | Snapshot with a "may be out of date" warning (decision 69) |
| Hooks that add context to an agent | Hooks record only (decision 9) |

# AIRK admin pages

Run `airk open admin` to open browser Admin on loopback. In VS Code, use **AIRK: Open Admin** to open the same management pages in an editor tab or **AIRK: Open Admin in Browser** to use your default browser.

## Opening the pages

- **Folders** adds and removes indexed folders and sets which paths are available to agents. **Review exclusions** on a folder shows what is left out: your exclusions, folders left out because of the size, and [generated files](../indexing/ingestion-limits.md#generated-files) such as logs. **Groups** saves named selections over folders and subtrees.
- **Agent setup** reviews the AIRK MCP entry, tests it against AIRK and manages optional skills. It works in browser Admin and VS Code Management. [Agent setup](agent-integration.md)
- **Usage** shows agent calls and failures by program, tool and indexed folder. Select a date window and copy the selected view as CSV. [Usage](../usage/usage-reporting.md)
- **Folders → Removed folders** lets you review and purge a removed folder's stored index. [Folder removal and purge](service-project-retirement.md)
- **Diagnostics** shows service status, index health, jobs and logs. Within it, **Storage** shows service locations and provides cache and closed-log cleanup. Open Diagnostics with `airk open diagnostics`. [Operations](../../operations.md)

Admin browser access uses the same-account peer check and AIRK's browser credential. MCP clients use separate admission. [Current Admin access contract](../../../crates/airk-https/src/admin_plane/CONTRACT.md#local-access)

## Earlier Admin pages

**AIRK 1.8 and 1.9.** The earlier pages and controls below are a development record.

The sections below record previous browser trust and management flows.

## How sign-in works

**AIRK 1.8 and 1.9 sign-in record.**

`airk` asks the service, over its owner-only control pipe, for a single-use
code. The page exchanges it once for the session cookie `airk_admin`
(`HttpOnly; SameSite=Strict; Path=/`) and an anti-forgery token that every call
carries. The cookie has no `__Host-` prefix and no `Secure` attribute, because
Safari keeps no `Secure` cookie on `http://127.0.0.1`. Cookies are not
port-scoped, so another local HTTP service on 127.0.0.1 could read or overwrite
it; `HttpOnly` and the server-side session binding limit that. Sessions end after 30 idle minutes or 12 hours, on sign-out, or when
the service restarts. Bearer tokens are refused on `/admin`, the admin cookie is
refused on `/mcp` and `/api/v1`, and every request must carry the exact `Host` and,
from a browser, the page's own `Origin`. Since U110 `/mcp` itself takes no token: it strips and ignores
any `Authorization` header, so any local process that can reach 127.0.0.1 can
read every index.

The service also checks that the browser's connection belongs to the same
local user (Windows: the connection's owning process; Linux:
`/proc/net/tcp`). **macOS has no such check yet, so the admin API answers
`admin_peer_refused` there.**

## Optional Arbiter stages

**AIRK 1.8 and 1.9 experiment.**

The approved source design separates **Focus** (independent
Qwen3-Reranker-0.6B ranking) from **Arbiter** (Qwen3-1.7B) evidence gathering;
the Large model (Qwen3-4B) was retired in step LH. The new stage controls
and profiles remain under implementation and qualification; inspect actual
native support rather than inferring availability from a visible model name.

Review configuration and consent per stage and immutable index. Selection is
not active readiness: authenticated assets, supported tasks/platform/backend and
current resource admission are separate requirements. Ordinary search, status
and Help never approve downloads. Focus can run with Arbiter off; turning both
off preserves ordinary retrieval. Missing or unavailable stages report their
reason and retain normal retrieval, including its existing completeness refusals.

Use the [Arbiter operator guide](../../history/campaigns/arbiter/user-guide.md) for model roles, measured
hardware requirements, offline provisioning, drain/removal and original-request
recovery. Actual CLI/schema definitions remain authoritative for control inputs.

<a id="what-works-in-this-version"></a>
## What worked in AIRK 1.8 and 1.9

Admin uses the same service handlers as `airk` for service health, catalog
pages, index status and progress, jobs, recovery plans, storage and logs.

The pages can start and cancel indexing, pause and resume indexes, change
watching, create recovery plans, and stop or restart the service. The
service generates each request's identity (never the browser), journals it
where `airk` journals it, and the reply carries `request: {nonce, state}`.
If the service's answer is lost twice the page reports the outcome as unknown
instead of retrying. After **Restart** the service exits and every admin
session ends; open the pages again once it is running.

**Workbench** searches indexed evidence within the selected base. Each
request names its base and the service checks it through delivery.

**Index library** (U6, U97, U98). The index library lists indexes, index
sets, with their sources, rules and policy state.

- **Set up an index:** fill in the name, folder, data location, collection,
  extra folders and watching. **Browse…** beside each path opens a folder
  dialog served by the service (`files.browse`, M24): drives, your home folder
  and the AIRK data location to start from, folders only, links shown but
  never entered, existing index folders marked. The data location defaults to
  a folder named after the collection inside the installation's data
  location; the setup creates it. The service's full review is shown, then
  **Create index** applies exactly that review. Index names must be unique
  across live indexes, regardless of case. A refusal identifies the index
  that already holds the name. A new index is read by its own name.
  Setup creates no group.
- **Indexing progress** (1.8.34, `indexes.progress`): on Overview and in an
  index's detail, the running job's phase, files committed of files found,
  publications, elapsed time, stalled and paused flags, and the pending and
  queued jobs; refreshed about every 2 seconds while work runs, with the
  complete result kept.
- **Index sets:** create, rename, add or remove member indexes, delete.
- **Index changes:** rename, source changes and retirement.
  Rename checks the same name rule as setup. If another live index uses
  the requested name, regardless of case, the refusal identifies that index.

Every change is drafted or previewed by the service and shown in full before
it is applied. The request identity stays in the service session, so the
page holds only a review token.

Removing or retiring something asks you to type the target's name. A wrong
name is refused and nothing is sent.

The page can be opened on a route: `airk open --page index-library
--for-folder <folder>` prefills a new index for that folder, and `airk open --page index-library --show-index <name>` opens one index. In VS Code, run **AIRK: Manage Indexes and Sources** for index management or **AIRK: Open AIRK Admin** to open the standalone console in your browser.

**Agent setup** links to folder sharing and shows `airk mcp config` for
printing the settings for your MCP client.

**Help** searches the installed guides, commands and examples. The help
corpus works when the service is stopped.

**Storage** lists the service's locations with their sizes (U100):
program, data, state, cache and logs.

- **Clean up the cache:** deletes every cache file.
- **Clean up closed logs:** deletes old log files, never the one being
  written.

Each purge first shows the exact plan, and runs only after you type the
location's path. In AIRK 1.8 and 1.9, indexes were removed in the Index library, never here. In 1.10, use
[Folders → Removed folders](service-project-retirement.md).

In AIRK 1.8 and 1.9, **Service** › **Start at sign-in** controlled login startup on Windows.
For 1.10, see [starting at sign-in](service-installation.md).

Read event history and usage reports from the private CLI. The [operation
table](../../../fixtures/split/i3/admin_operations.json) lists the current
serving surfaces.

The pages are built from `packages/admin` (`npm run build`; `npm run check`
fails when the committed bundle in `crates/airk-cli/admin-assets/` differs
from its sources) and embedded in `airk`; they work offline.

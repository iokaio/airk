---
id: recovering-errors
title: Recover from an error
route:
area: guidance
aliases: error, retry, disconnected, timeout, stale, failure, recover, invalid file, permission, lost acknowledgment, project_capacity_busy, project capacity, projects in memory
related_airk_help: ts-not-indexed, index-health, request-recovery, ts-stale, index-rebuild
---
# Recover from an error

Errors keep their diagnostic code while the UI explains the next useful step. Query failures leave forms editable. Correct the input or connection, then retry deliberately. A failed or timed-out read does not justify rebuilding a collection or replaying a management operation.

## Common cases

- **Disconnected service**: inspect airk service status or service health; these observations do not start the service. Use airk service start or AIRK: Start AIRK Service for an intentional start. Ordinary online commands may start a service that exited, but honor a saved explicit Stop. OS login startup is a separate installation choice; macOS login registration is unavailable in this build. Reconnect alone does not clear Stop.
- **No selected project**: review the workspace registration in Indexes > Index library. Projects outside this window are listed for management but cannot be selected as this window's evidence source.
- **Restricted Mode**: use Manage Workspace Trust to open VS Code's own trust review. This action does not run AIRK native work, register folders or issue grants. Native commands are hidden or disabled while workspace trust, native execution or active client authority is unavailable; their handler guards still refuse direct invocation. Navigation, bundled help and local logs remain available.
- **Revoked or disposed client**: this is separate from Restricted Mode. Reopen AIRK after the client or window has been renewed. A lost client cannot apply an earlier review or publish a delayed result.
- **Native execution off**: the User setting still prevents AIRK native processes and new native requests. Turning it off does not alter VS Code's workspace trust decision.
- **Stale binding, citation or publication**: confirm the current project, refresh status and run the originating query or strategy again. Old handles and shared snapshots cannot be retargeted to another project. Review existing draft work before applying a new proposal.
- **Vectors unavailable**: use lexical search, or review Vector search/model setup for the intended index in the Index library. Querying does not install a model or start enrichment automatically.
- **Invalid imported plan or strategy**: check the schema, file format, size and reported field. Loading leaves the current draft intact until a validated replacement is explicitly accepted. AIRK Markdown plans import as draft tasks without complete evidence metadata; JSON exports preserve exact state/provenance.
- **Save refused**: choose a local workspace destination, resolve unsaved editor changes or review a changed/linked target. Remote folders use Open as draft and the editor's Save command. A refused save is not permission to bypass containment or overwrite another editor's work.
- **Expired/conflicted suggestion or share token**: ask for a new proposal or explicitly share a fresh reviewed snapshot. Keep the current draft when its revision changed.
- **Request queue full**: wait for pending work, narrow queries or review/discard unneeded Inbox proposals. Repeated clicks do not increase capacity.
- **Project capacity busy** (`project_capacity_busy`): this machine keeps a limited number of projects in memory at a time, and another project is in use. With the Balanced or Responsive memory preset, AIRK keeps 1 project on machines with less than 16 GB of memory, 2 with 16 GB, 4 with 32 GB and 8 with 64 GB or more; Throughput keeps twice as many. Try again when the other project is idle, or choose a larger memory preset in AIRK's service resources. An explicit memory limit replaces these caps with what that budget allows. When memory is actually short, the same code appears without the cap; wait for running work to finish.
- **Agent cannot connect after reinstalling AIRK**: inspect the native agent verification report, current discovered HTTP address (an `https://` entry from an older AIRK needs Reconnect). Use the reviewed native connect or repair flow for the original connection and configuration entry. Stdio entries and the old launcher are retired. Preserve unrelated entries and any displaced file recovery receipt. A refusal, unknown outcome or changed file requires inspection of its original identity; do not rewrite it blindly. Reconnect the external agent separately after a successful file update; AIRK never claims that a running agent loaded new configuration.

## A read timed out

Read requests stop waiting after three minutes; interactive dialog/action requests have a longer deadline. The UI clears its waiting state and ignores late replies. You may retry a read or narrow its scope. Check Activity when native work may still be running.

Overview and Service status polls have a separate 15-second deadline and reconnect after expiration. Late replies cannot replace newer observations. MCP status allows up to ten seconds for shared cold setup, followed by a two-second observation budget, and reports unknown readiness with null evidence on expiry. An accepted native exchange remains owned until completion or its transport deadline; use diagnostics when detailed runtime, job or watcher observations are needed. A watcher that has not reported since startup is unconfirmed, while confirmed failures remain warnings. Published index information stays visible.

## An action's outcome is unknown

An action can have effects even when its acknowledgment was lost. Unacknowledged indexing/configuration requests stay internal: AIRK logs them and checks native receipts in the background without confirmation notices or retry/forget controls. File saves and proposal application can separately report REQUEST_OUTCOME_UNKNOWN; check the saved file or proposal status before repeating those actions.

The UI checks uncertain job/configuration acknowledgements through their read-only native receipts. Missing receipts never cause automatic replacement writes. Accepted native work can resume under its original identity and recovery budget. Saves, proposal application and repair are never automatically replayed by the UI. Preserve logs and exact request identities while diagnosing. Keep original files and useful index state; use Repair only after ordinary status/reconnect checks reveal a reason.

## Help and support

Help search and bundled engine guides work offline. If Live reference fails, choose Back to the bundled topic. About AIRK links to the Ioka Discord community, GitHub Issues and the contribution guide. Review diagnostics for private paths, source content and tokens before sharing them.

## Extension updates and notices

AIRK 1.8.12 and later replace their running interface automatically after verifying an installed update. An open Explorer closes and reopens on its previous screen, with one Explorer per VS Code window. A closed Explorer stays closed. Native runtime installation and accepted indexing work have their own lifecycle.

For the first transition from a running 1.8.11 or older version, use **Restart Extensions** in VS Code's Extensions pane once to activate the new loader. Older running code cannot acquire it until VS Code loads the replacement.

Use **Dismiss notice** (**×**) to remove an update or connection banner, error notice or action outcome. The saved dismissal applies across Explorer screens and survives reopening. Different updates and outcomes can still appear. Dismissing a notice does not cancel work or change permissions; service details and logs remain available. Agent connections have separate guidance in Agents.

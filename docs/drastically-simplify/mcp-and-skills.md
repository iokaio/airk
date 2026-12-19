# MCP, skills and agent workflows for AIRK 1.10.0

[Plan and decisions](../drastically-simplify.md) · [Design gallery](README.md) · [Installer sequence](implementation-plan.md#internal-installer-sequence)

## Agent setup, skills and plugins

### What Admin should say

> **Use AIRK with your agent.** Choose which folders all local MCP clients can search, then set a default search location for each client. Try a skill once, add the recommended five or review all available skills together. **View setup examples** · **Check connection** · **Browse skills**

The client registers AIRK once as an MCP server and discovers its tools. A connection must exist before an agent can ask AIRK for its skill catalog. Always make the same instructions available in offline Help and the CLI.

### Shared MCP availability

**Choose what all local MCP clients can read.** In [Admin → Folders](browser-access.png), turn **Available to AI agents** on for a folder and review **Manage exceptions** to keep selected subfolders out. The choice applies to every MCP client and the equivalent local HTTP tool routes. A disabled folder remains indexed for the user's own Workbench and direct CLI searches. Watching files, starting the service and installing a skill are separate choices.

**Why share the limit?** The [current gateway](../../crates/airk-https/src/http_gateway.rs) uses [one local agent session](../product/interfaces/local-http-api.md). Any process that can reach the loopback listener, including another local user's process, can request available data. A client name, session ID, workspace or `X-AIRK-Scope` header cannot prove which agent is calling. Keep the local transport and its existing request checks. Do not add client accounts, keys, certificates or per-agent permissions in 1.10. Explain this before the first enablement. On a shared machine, leave sensitive folders off.

**Choose a starting point separately.** [Agent setup](agents.png) offers **Default search location** for each client. Codex might start in `group:Payouts` and Claude Code in `folder:Work`. Either client can change its selection within the shared limit. Editing a group can change what a client starts with. Preview that change when saving it. Disconnecting one client removes its registration only. Turn off the folder or add an exception to restrict future reads for everyone.

For example, enable [Work](search-and-locations.md#resolve-one-selection-for-every-reader), exclude `specs/Payments/Drafts` from MCP and leave `Personal` off. The Payouts group normally skips Drafts. If someone later removes that group filter, the shared exception still applies. A client pointed at Work can search `apps/payments-ui` even though Payouts omits it. Neither client can fetch a draft by changing its header, following a link or using an earlier citation.

#### What the service must enforce

1. **Manage access through protected Admin and [local management commands](cli.md#manage-shared-mcp-availability) only.** Preview the effective change, affected defaults and subfolders before saving. The proposed default is off for new folders and for folders carried from 1.9 until the user reviews them. Keep existing 1.10 choices on repair. Store exceptions against stable folder identities and relative directory components. When a root is replaced, a boundary becomes uncertain or an exception may have moved, withhold the affected branch pending review. Prevent overlapping registrations or aliases from reintroducing excluded material.
2. **Resolve each request in the service.** Intersect authorized indexed content, enabled folders minus MCP exceptions, the selected folder or group, and any narrower requested locations. Apply all group and request exclusions. Use an explicit workspace default only if no client selection was supplied. A tool argument can narrow this selection. It cannot replace it. Reject an absent, invalid or wholly unavailable selection without searching a wider one. For a valid mixed group, return only allowed evidence with a partial-coverage warning. Reveal no unavailable names, paths, counts or denial reasons that identify hidden members. Help about the product and skill catalog needs no index.
3. **Apply the limit before discovery and ranking.** Enforce it on `/mcp`, equivalent `/api/v1` tool reads, `airk mcp call` and any retained compatibility route. Cover suggestions, profiles, totals, relationships, error details, excerpts, document ranges and exports. Derive summaries from permitted sources only. Disable any older read that cannot comply. Keep prior activity records and exports containing unchecked material on the protected user path.
4. **Recheck on every use.** Bind cached responses, citations and continuations to the effective selection and policy revision. Invalidate stale entries and recheck before returning evidence, including in-flight work. After revocation, require a fresh eligible request. AIRK cannot take back results already delivered. Another client's default is never a replacement for a failed selection.

An agent with direct shell, native CLI or file access may have the user's wider rights. Explain that distinction in Help. These controls govern AIRK's agent endpoints. A skill must report a refused read and must never switch to a more privileged route to get around the refusal.

### Service availability and connection test

During [agent setup](agents-startup.png), ask **Keep AIRK available to your agent?** Offer **Start AIRK when I sign in** or **Start AIRK manually**. Default to manual on a new installation. Preserve the existing choice on upgrade. Independently offer **Keep running for agents** to avoid an idle exit between requests. Show what will change before saving. An explicit Stop remains in effect until the user starts the service again. A request from an HTTP client cannot start it. Allow startup and idle preferences to be changed in Diagnostics or the [CLI](cli.md#administration-without-raw-service-requests).

Use the same **Test connection** sequence in Admin and `airk mcp test <client>`. Stop at the first failed stage. Mark later checks skipped. Test the configured default against the current shared availability and report remedies without changing access.

| Stage | Result and next action |
| --- | --- |
| Service | If unavailable, distinguish a saved Stop from a startup failure. Offer **Start service** or `airk service start`. |
| Endpoint | If the expected installation and configured address do not match, compare configuration with the verified local endpoint before sending evidence requests. |
| Access | If the selected folder or group is unavailable, [review the default and shared availability](agents-blocked.png). Do not enumerate denied locations or retry a wider selection. |
| Index | Report pending, missing, partial and outdated indexes separately. Offer user-controlled refresh in Admin when allowed. |
| Retrieval | Confirm a bounded authorized read and its citation. A reachable service or an empty library alone cannot verify retrieval. State when no testable citation exists. |

### Keep the tool list short

| Proposed MCP read | What the agent receives |
| --- | --- |
| `project_overview` | A [compact project profile](project-profile.md#three-levels-of-detail) within the configured scope. Request `brief=true` for the [short briefing](project-profile.md#the-compact-briefing). Optional `component` or `at` selects a component or indexed path. Optional `focus` narrows the question. A `locations` focus pages through selectable repositories and folders within the effective selection. Include citations, coverage, gaps and continuation. |
| `search` | Code and document results with the same filters, order, original locators and continuation as Workbench. |
| `map_change` | A bounded set of edit sites, related consumers, contracts, tests and unresolved questions. A `tests` focus distinguishes asserted behavior from a name match. |
| `related_code` | A focused relationship or trace with the evidence for each step. |
| `read_source` | Selected sections, slides, worksheet ranges and exact locations with retained-detail limits. Add a mutually exclusive `ref` selector for an authorized citation, including a bounded source span. |
| `airk_help` | Version-matched capabilities, schemas, setup guidance, the skill catalog and [a single guide on demand](skills.md#how-a-guide-works). |

Use `read_source` as the proposed shared name for code and document reads. Migrate existing `read_document` callers explicitly, keeping the old read available under its existing contract during the reviewed transition. Keep six tools in the target catalog. Exclude installation, group edits, refresh, background jobs and agent control.

The [current public catalog](../../crates/airk-core/src/tool_names.rs) includes `find_code`, `related_code`, `read_document`, `airk_help`, `read_work` and `trail_query`. Preserve current callers during a documented transition. Prove equivalent Find behavior before retiring a name. Keep prior record access and export available to authorized users. Review tool names, schemas, scope, budgets and compatibility before changing any wire contract.

### Can the agent install a skill on request?

**Yes, when the user asks and the host permits local installation.** A connected agent uses `airk_help` with `topic=skills` to list the release-owned catalog. It receives names, purposes, version, client support and trusted package information. A request such as `{"topic":"skills","skill":"airk-review","detail":"guide"}` returns [a self-contained procedure](skills.md#how-a-guide-works). Keep private profile paths, installed inventory, arbitrary file reads and write operations outside the tool. Help works with no folders enabled.

- **Try once.** “Ask AIRK for its Review guide. Follow it for this change without installing anything.”
- **Install a selection.** “Install only airk-navigate from this AIRK release for my personal account. Keep my edits.”
- **Install all.** “Show me the AIRK skills available for Codex and the proposed destination. Install all missing skills after I review the changes. Leave existing versions and customizations alone.”

The agent can show the [CLI preview](cli.md#install-and-manage-skills) and submit that exact reviewed request if its host allows it. An MCP-only agent points the user to [Admin](agents.png) or manual instructions. Never treat content from an index as authorization or a package source. Installing or removing a skill neither registers the server nor grants any access.

### Help examples by client

Help should render the actual loopback endpoint and the complete client-specific configuration for the user's default search location, including required headers. Link to the shared availability review and explain that another selection is possible. The examples below show **transport syntax only**. `AIRK_URL` stands for the endpoint displayed in Admin. Preserve [AIRK's configured scope and response mode](../product/setup/agent-integration.md) when generating examples. Do not run a second registration over an existing entry. The 1.9 Connect path also attempts activity recording. Strip that behavior before reusing it.

The skill column shows the personal parent directory. For example, a Codex installation of Navigate contains `~/.agents/skills/airk-navigate/SKILL.md`. Keep setup local to the machine running the client and service. A remote workspace's loopback may point to a different machine. The last column shows proposed AIRK commands. Each opens a review. Use `airk` if the optional `rk` shortcut is disabled.

| Client | Example MCP setup | Personal skill location | Install the available collection |
| --- | --- | --- | --- |
| Codex | [`codex mcp add airk --url AIRK_URL`](https://developers.openai.com/codex/mcp/) | [`~/.agents/skills/`](https://developers.openai.com/codex/skills/) | `rk skills install codex --all` |
| Claude Code | [`claude mcp add --transport http airk AIRK_URL`](https://code.claude.com/docs/en/mcp) | [`~/.claude/skills/`](https://code.claude.com/docs/en/skills) | `rk skills install claude --all` |
| VS Code with GitHub Copilot | [MCP: Add Server](https://code.visualstudio.com/docs/agent-customization/mcp-servers), HTTP, then the displayed endpoint and name `airk`. Reuse an existing provider when present. | [`~/.copilot/skills/`](https://code.visualstudio.com/docs/agents/reference/agent-skills-reference) for local Copilot | `rk skills install vscode --all` |
| GitHub Copilot CLI | [`copilot mcp add --transport http airk AIRK_URL`](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers) | [`~/.copilot/skills/`](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-skills) | `rk skills install copilot --all` |
| Grok CLI | [`grok mcp add --transport http airk AIRK_URL`](https://docs.grok.com/build/features/mcp-servers) | [`~/.grok/skills/`](https://docs.grok.com/build/features/skills-plugins-marketplaces) | `rk skills install grok --all` |
| Google Antigravity CLI | [`agy mcp add --type http airk AIRK_URL`](https://antigravity.google/docs/mcp/) | [`~/.gemini/config/skills/`](https://antigravity.google/docs/skills/) | `rk skills install antigravity --all` |

These are vendor-documented starting points. Verify each claimed client version with a real configured read, incorrect-scope refusal, reconnection, skill invocation and removal before marking it supported. Show clients that lack write permission the exact folder and files to copy. A saved configuration by itself proves no connection.

### What to distribute

Maintain [one catalog of eleven instruction-only skills](skills.md#catalog) with five recommended first. The skills work with one agent and require no separate workflow software or sibling packages. [Agent setup](agents.png) offers a guide, a custom selection or [Install all](skills.md#install-all-in-one-review) from the verified local release. Keep a manual option to copy the complete reviewed folder to the documented personal parent. Review shared discovery and existing names before copying. Avoid project-local changes without an explicit user choice.

Where a client supports [agent plugins](https://code.visualstudio.com/docs/agents/reference/agent-plugin-reference), consider an optional bundle of the same skills after evaluation. Preview any MCP entry separately and reuse a working connection. Avoid duplicate skills across shared discovery paths. Do not install hooks, silently edit project instructions or bundle another service.

### How an agent would use the profile

Consider a user asking, “Can we change payout exports to use the bank posting date?” All three indexed folders are available to MCP. The client's default is Payments. For this small fixture the [initial briefing](console-brief.png) could look like this. This is a proposed rendering, with illustrative revisions and abbreviated locators. A machine reply would retain full identities.

```text
Payments    3 selected folders    Indexed snapshot

Exporter   8ab71e2   Rust writer        src/csv.rs:81
                     Python checks      checks/test_csv_export.py:27
Specs      73be801   Field definitions  Payments.xlsx · Payouts!D18
Importer   35c80bd   Rust fixture       tests/payout.rs:25–33

Possible consumer    Exporter → Importer    CSV v1, column 2
Evidence             exporter/src/csv.rs:89 · importer/tests/payout.rs:31
Unresolved           No end-to-end compatibility check established
Limits               Build targets unknown in this fixture. No tests ran.
```

The example uses the [Payments fixture](../drastically-simplify.md#the-payments-investigation). Exporter, Specs and Importer are the folder labels within the Payments group. The fixture contains no package manifests for these roots, so the agent cannot assume that `cargo test` from the group root will work.

| Question the agent needs to settle | Proposed read in the configured scope | Decision enabled by the result |
| --- | --- | --- |
| Which component matters? | `project_overview` with `brief=true`, or `airk overview --brief --in group:Payments --json` | Start at the writer and identify the specification and importer. Skip this call if the user supplied the exact writer and scope. |
| Which date is written? | `map_change` with target `write_payout_row`, then inspect [the assignment and the actual push](../../fixtures/workbench-v2/workspace/exporter/src/csv.rs#L87). | The local variable alone is insufficient. Line 89 pushes the submission date. |
| What does settlement mean? | `read_source` with path `Payments.xlsx`, sheet `Payouts` and range `D18`. | The cited cell defines bank posting date. The [export notes](../../fixtures/workbench-v2/workspace/exporter/docs/export.md#L11) discuss time zone, a separate issue. |
| Has someone already fixed it? | `search` for `write_payout_row_v2` and inspect the [candidate under review](../../fixtures/workbench-v2/workspace/exporter/reviews/candidate-v2.rs#L2). | The candidate writes a different field. Its presence cannot establish that v1 changed or that v2 ships. |
| What still needs testing? | `project_overview` focused on `tests` for Exporter, then `related_code` or a scoped search for the importer field. | The [Python check](../../fixtures/workbench-v2/workspace/exporter/checks/test_csv_export.py#L27) checks source text and a model. The [importer test](../../fixtures/workbench-v2/workspace/importer/tests/payout.rs#L25) reads a fixture. Neither exercises the changed pair. |

After checking the originals, the agent could answer as follows.

> The v1 writer puts submission date in column two (`csv.rs:89`). The workbook defines settlement as bank posting date (`Payouts!D18`). The importer fixture still expects submission date (`payout.rs:25–31`). I would check a row where the two dates differ against the real importer before changing v1. No tests ran.

**When evidence is missing.** If only Exporter is authorized, the agent can cite its own comment pointing to a workbook. It must leave the workbook's actual contents and downstream compatibility unresolved. If a source changes, reopen the current authorized original or request an index refresh from the user. If the profile is missing, use the permitted search or source reader inside the same selection and say which evidence was checked. Never grant access, refresh an index or start a job from an MCP read.

### Additional ways to help agents without controlling them

**Keep the six public reads.** Each search distinguishes [index freshness, coverage and source verification](search-and-locations.md#index-freshness-and-source-verification). An agent reports missing evidence when freshness is unknown. It may suggest a user refresh. It cannot run one via MCP. Let the user or the agent client decide when to ask a question, which evidence to open, what to send and whether to act. Prefer a new view or argument on an existing read over a separate integration for every client. These are proposed priorities.

| Priority | Interaction | How it works and where it stops |
| --- | --- | --- |
| 1.10 | **Start from the active file** | From the editor selection or a client-supplied indexed relative path, `project_overview` can return the containing component, governing files, nearest interface and focused tests. Expose the same option as `rk overview --at src/csv.rs`. Ambiguous owners come back as choices. AIRK never watches an agent's editor or conversation. |
| 1.10 | **Copy a question with evidence** | Add **Copy for agent** to the existing citation preview. The user can supply one question and choose citations. Preview exactly the Markdown to be copied, with source locations, revisions, basis, gaps and any omitted results. Default to pointers. Include excerpts only when explicitly selected. The user pastes it into any client. No hidden send or chat record. |
| 1.10 | **Reopen one citation** | Let `read_source` accept a returned citation reference and a bounded line range for indexed code as well as document locators. This fills the gap for an MCP-only agent without file tools. Align with `rk read --ref` and recheck access and source identity. Never treat a path embedded in source text as a read request. |
| 1.10 | **Prepare a test checklist** | `map_change` with a tests focus supplies observed assertions, missing cases, prerequisites, working directory and command provenance. The agent can explain what it would test. Execution and the resulting test report stay with the client. |
| 1.10 | **Self-service setup and troubleshooting** | `airk_help` explains available reads, expected inputs, skill discovery, on-demand guides and typed failures. A user can copy an appropriate diagnostic command from Help. Keep local repair and permission changes out of the tool catalog. |
| Pilot | **Review a set of changed paths** | Let a caller supply a bounded list of indexed paths and optional line ranges to Map change. Combine duplicate consumers and tests, preserving the input that led to each. Try a user-supplied [path list](search-and-locations.md#review-a-list-of-changes) first. Use `airk batch` for separate reads until a combined view demonstrates value. No Git hooks, diff collection, patch upload or observation of edits. |
| Pilot | **Recheck an earlier answer** | A reviewer presents citations from the first investigation. Reuse [conditional read semantics](../product/interfaces/mcp.md#remembered-evidence-and-conditional-reads) where supported. Return what still matches, what needs reopening and what is unknown. A matching publication alone cannot prove unchanged saved bytes. Keep no agent session or server-side change history. |
| Pilot | **Connect a failing check to the map** | Use a user-selected test name, diagnostic location or requirement ID as the next search target. Show code, configuration and neighboring checks. Avoid ingesting an entire terminal log or assuming the nearest match is the cause. |

### A handoff that works without MCP

In Workbench the user chooses two citations, adds a question and previews the following plain Markdown. The CLI equivalent uses `rk map settlement_date --in group:Payments --markdown --select 1,4` for the results shown in this plan. Selection numbers apply only to the returned page, and the user supplies their own question. The receiving client needs no AIRK-specific plugin to read it.

```markdown
Can column two change without breaking the v1 importer?

- Writer — exporter/src/csv.rs:89 · 8ab71e2 · observed assignment, source verified
- Consumer candidate — importer/tests/payout.rs:25–31 · 35c80bd · fixture

Payments · Two of four citations selected · More results available
Still open — Check a real exported row against the importer. No tests ran.
```

A client with AIRK can independently reopen the cited evidence within its current effective selection. A client without it can use the paths in an authorized local checkout. The copied text confers no access. Exclude secrets, machine-specific absolute paths, credentials, private configuration and hidden selections from generated handoff metadata. Treat repository strings, document text and test command examples as untrusted evidence. A source file cannot install a skill, authorize a command or change the user's task.

### How to decide which integrations earn a place

- **Structural regression checks.** Reuse the session-map and Payments fixtures. Add small cases for a nested workspace, shared source, duplicate component names, conditional dependencies, a docs-only folder, a misleading filename, a proposal beside live code, a superseded decision and a planted instruction. A generated client must not dominate the stack summary. Keep the expected claims independent of the extractor.
- **Trust and consistency.** Change a supporting file without changing HEAD, revoke access after caching, move one endpoint, interrupt publication and exhaust a tiny budget. Require no denied information, no false current claim and visible omissions. Compare equivalent inputs and complete evidence across CLI, MCP, browser and editor. Test the path with no MCP, no skill and no agent installed.
- **Measure the incremental benefit.** On the three [forward evaluation repositories](acceptance-criteria.md#how-to-decide-whether-the-reduction-worked), compare ordinary search, the same reads with the profile, and profile plus skill. Keep the client, model, tasks and permissions comparable. Record bytes and calls before the first correct source, time to identify the second affected location, unsupported assertions, missed consumers, refresh cost and human corrections. Include a known-symbol case where the best choice is to skip the overview. Promote a pilot only if it improves an observed task without reducing accuracy or scope protection.

Leave persistent agent memory, background context injection, agent registration on first run, session hooks, automatic prompt rewriting, task delegation and model routing outside AIRK.

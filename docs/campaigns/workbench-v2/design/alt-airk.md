# AIRK Workbench console

## Independent evaluation

Make `airk workbench` a keyboard-first console. The concept's best ideas are a common prompt across installed clients, a compact view of work the selected agent starts, and clear labels for capabilities that differ by provider. Workbench pairs the prompt with indexed evidence, an outgoing preview and a local decision another person can reopen. Build the console around that loop. [CLI parity](../cli-parity.md) · [Four Workbench role flows](../design-recommendations-v2.md)

The console starts one selected agent CLI only after the person confirms a turn. That CLI can start approved children while **Allow sub-agents** is on. AIRK runs no planning loop, schedules no agent work, routes no model, and approves no action. The foreground client owns the interaction. The existing temporary Workbench host owns admission, the provider process, and its children. The resident service owns native reads, records and optional scoring. [Decisions 1, 2, 16–19 and 26](../decisions.md) · [Host contract](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md)

| Concept proposal | Assessment and disposition |
| --- | --- |
| Use the five installed CLIs through one prompt with mode, billing, limitations and progress | **Fits.** Extend the terminal presentation. Workbench already has the structured host and provider adapters. Show the observed route and readiness. The user installs and signs in through the vendor. Workbench uses the existing, unredirected profile under decision 22. [Adapter owners](https://github.com/iokaio/airk/tree/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench) · [Decision 22](../decisions.md) |
| Start a fresh Rust product, normalized broker, SQLite state, transcript and supervisor | **Duplicates existing owners and conflicts with lifecycle and packaging.** Reuse the lightweight client and resident service from decision 19, the canonical read handlers, the existing owner channel and recorded formats. A long-lived supervisor keeping children after console exit conflicts with the temporary host. [Decisions 1, 11, 18, 19 and 26](../decisions.md) · [CLI parity](../cli-parity.md) |
| Use any selected CLI as a coordinator and show named mixed-provider children | **Fits within a turn.** The user can stage a delegation request in the prompt. Only the selected running agent can create a child on the admitted route. Show the four-start default, distinct destinations and per-child Stop. Direct human shell dispatch, AIRK scheduling, automatic retries and unattended runs exceed the exception. [Decisions 2, 16 and 17](../decisions.md) · [Private child route](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/children/README.md) |
| Global Auto mode and approvals decided by the coordinating agent | **Conflicts.** Keep the client's automatic edit mode where supported, the opt-in **Ask before editing** control and the offered permission choices for the human. Keep effective mode and filesystem enforcement distinct. An AIRK-wide grant policy or an agent answering a permission requires a new decision. [Decisions 4, 24 and 25](../decisions.md) · [Host permission rules](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md#turn-and-approval) |
| Plan, change client/model, and resume work in a familiar way | **Fits with boundaries.** A person can ask the selected CLI for a plan in an explicitly sent read-only turn where that mode is enforced. Preserve the Workbench conversation across client changes by reviewing curated history for the new destination after the old turn settles. Vendor resume is a separate, same-client choice. AIRK model selection, fallback routing and transferring live workers, grants or vendor sessions across clients exceed this plan. [Decisions 2, 3 and 22](../decisions.md) · [Composer and client control](../implementation-plan.md#phase-2--integrate-search-chat-and-verification) |
| Inspect and install skills across providers, offer live native pass-through | **Partly fits.** Reuse the visible Workbench skill in the frozen packet. A later read-only inventory can distinguish an installed skill from one the session confirms it loaded. Auto-install and reconciliation would write into native profiles and require a separate decision. For native-only functions, give the official command to run separately. Managed in-place transfer, raw PTY relay and automatic integration of changes are outside this extension. [Decisions 2, 4, 9 and 22](../decisions.md) · [CLI parity](../cli-parity.md) |

### What carries over from web and VS Code

These are console design targets. An advertised feature depends on its existing Workbench operation and the capabilities of the installed pair.

| Benefit | Carryover | What the console delivers |
| --- | --- | --- |
| Search and evidence | **Full for indexed reads, partial for editor entry** | Search, Find, Related, coverage, indexed revision, source location, continuations and evidence curation. Print citations with paths and locators and open the indexed passage. VS Code's unsaved selections and in-editor decorations have no direct terminal equivalent. A pasted selection can be separately labeled as user input. |
| Outgoing evidence preview | **Full** | Show prompt, skill, curated history and redacted attachment separately. Inspect, trim, edit, pin, remove or disable evidence, see bytes and limits, and confirm the frozen packet against the disclosed route. Keep the omission ledger local. |
| Records | **Full on the private owner channel** | Save, reopen, trace and transfer permitted decisions, briefs, notes and change reports with native IDs, retention and citations. Keep exact CLI operations for import, export and owner settings even where a screen links to Help. |
| Trail | **Partial** | Render the same retained witnesses, scope, capture mode, gaps and coverage as the other human surfaces. A CLI-generated report, a tool outcome and an output assertion have different evidentiary weight. Unobserved provider actions and expired or outline-only text cannot be recovered from the console. |
| Permissions | **Full for supported relays** | Show the exact pending action, origin, target, boundary, offered choice and response status. Only the bound human answers. Advisory, unavailable and denied remain distinct, including where a native-only interaction is needed. |
| Sub-agents | **Full for admitted host controls, partial for visibility** | Show scoped list, read and Stop, plus the user's ability to ask the parent to delegate on the next confirmed send. Display supported child output and gaps. A vendor-native subprocess outside the observed route has no equivalent board control. Browser turns keep children off under decision 26. |
| Help | **Full** | Open canonical Help and a contextual command palette locally. An optional Help turn goes through an explicit Send with the approved read-only and no-children constraints. |
| Feedback | **Full** | Reuse `/feedback` with the pinned tracker, the exact public issue preview, secrets handling and interactive Submit. Offer the existing manual handoff when the configured GitHub CLI is unavailable. [Feedback design](../feedback-issues-analysis.md) |
| Scoring | **Full where the service supports it** | Show settings, effective mode, reason and unscored fallback. Use the same service-only Qwen operation and qualified target policy as the other clients. The console has no model runtime. [Scoring contract](../scoring-contract.md) · [Decisions 19 and 23](../decisions.md) |

Editor-integrated redlines, unsaved buffers, and graphical maps have **no direct console equivalent**. Where a canonical result is available, present its facts as a text diff, a citation, or a table with completeness and retry information. Decision 18 covers actions and their results across surfaces. [CLI parity action map](../cli-parity.md#action-map)

### What the provider survey contributes

The vendor documentation describes structured streams and saved native conversations, with different permission and session semantics. Workbench already supplies the adapter layer. Each console feature should use the existing adapter's versioned capability, including when a documented native feature is unavailable through that route. The table records documented interfaces for design purposes. Compatibility on a specific platform, executable, account and mode needs separate evidence.

| Provider | Documented surface and design implication |
| --- | --- |
| Codex | App Server exposes threads, streaming turns, interruption and approval requests. Native resume uses a thread ID. Use the existing adapter and keep native resume distinct from reopening a Workbench record. [Codex App Server](https://learn.chatgpt.com/docs/app-server) |
| Claude Code | Print mode provides structured output and native resume. The permission-prompt bridge is version- and tool-dependent, and the documented MCP prompt tool cannot authorize an operation requiring user interaction. Expose only the requests the installed adapter can relay. [Claude Code CLI reference](https://code.claude.com/docs/en/cli-reference) |
| GitHub Copilot | Copilot's stdio ACP interface is documented as public preview, and some settings are established at server startup. Qualify the adapter's actual mode and offered choices. [Copilot ACP](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) |
| Antigravity | Google documents `agy acp` and separately documents headless streaming. Use the existing platform-qualified adapter route and observed capabilities. Display action outcomes independently of the process exit. [Antigravity ACP](https://antigravity.google/docs/ide/extensions/acp/) · [Headless mode](https://antigravity.google/docs/cli/headless/) |
| Grok Build | The vendor documents `grok agent stdio` with streamed ACP updates and separate completion metadata. Report those signals separately and qualify choices and scope per installed version. [Grok headless and scripting](https://docs.grok.com/build/cli/headless-scripting) |

ACP supplies a list of offered options with opaque IDs. That common shape does not establish equivalent OS enforcement or authority across clients. Skills also vary in discovery and precedence, including workspace, user and plugin sources. A future inventory must distinguish discovered, effective and observed-in-session state. Orca's distinction between a task, its execution attempt and a reported result is a useful precedent for what to show on the board. Use Workbench's existing turn and witness identities for those distinctions. [ACP tool calls](https://agentclientprotocol.com/protocol/v1/tool-calls) · [Codex skills](https://learn.chatgpt.com/docs/build-skills) · [Claude skills](https://code.claude.com/docs/en/skills) · [Copilot skills](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-skills) · [Antigravity skills](https://antigravity.google/docs/skills/) · [Grok skills](https://docs.grok.com/build/features/skills-plugins-marketplaces) · [Orca orchestration](https://orca.dev/docs/cli/orchestration)

## Opening the console

`airk workbench` opens the interactive console. `airk workbench --console` explicitly selects the same interface. `airk workbench --web` opens the browser Workbench through the current browser launch route. The console replaces the terminal chat command and its separate line-mode entry. It carries forward the existing host, live owner, draft and turn behavior. The console ships before the manual-test installer. [Decision 31](../decisions.md#decision-31--opening-workbench) · [Client parser](../../../../crates/airkctl/src/cli.rs)

| Command | Behavior | Scripting and `--json` |
| --- | --- | --- |
| `airk workbench` | Open the console in the supplied project or show a project picker. Document the default in Workbench Help and completions. | Non-TTY input gets the existing typed usage refusal with links or hints to the one-shot commands. With `--json`, the interactive screen uses the terminal lane and stdout carries typed NDJSON only. |
| `airk workbench --console` | Explicit console entry. Uses the same parser inputs, owner and interaction as the default. | Same terminal and stdout requirements as the default. |
| `airk workbench --web` | Open the browser Workbench using the existing project and trust path. | Preserve the browser route's output and refusal behavior. |
| `airk workbench <subcommand>` | Use the existing one-shot operation, such as `search`, `preview`, `project` or `record`. | Keep each operation's existing inputs, output and authority. Noninteractive callers choose the appropriate one-shot directly. |

Treat a conflicting presentation flag or a presentation flag combined with a one-shot as usage. With `--json`, keep terminal paint and prompts on an interactive lane separate from stdout. A redirected input, a preview file and JSON output supply data only. Send and permission answers still require a verified interactive owner. Opening either view starts zero agent CLIs. Show a stopped service or unavailable project with the existing recovery command. [CLI parity action map](../cli-parity.md#action-map)

## Console workflow

Choose a project and inspect its indexed scope independently of the intended write folder. Show which indexes are ready, which are unavailable and which adapter, mode and child setting would apply. Keep the project and current turn visible when moving between views.

![Start screen showing the project, indexed scope, intended write folder and client settings.](cli-images/01-start.png)

Search before choosing an agent. Open a result at its indexed revision, add the selected passage to the draft or pin it, and show partial coverage and the continuation alongside the results. Narrow displays stack scope and the selected result.

![Search with two indexed citations, a selected passage and partial coverage.](cli-images/02-search.png)

Typing prepares a draft. Send shows a frozen packet and awaits the existing explicit confirmation. A change of scope, destination, history, skill, mode, child destination or evidence invalidates the shown binding. A removed item contributes zero attachment bytes or metadata. The console names the vendor before first Send and exposes the complete redacted packet and its byte cap. Use the canonical preview and admission claim. [Full-draft preview contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/src/workbench_packet/CONTRACT.md) · [Parity](../cli-parity.md#find-and-curate-evidence)

![Outgoing packet preview showing destination, prompt, skill and history, one pinned passage and its byte budget.](cli-images/03-outgoing-preview.png)

Stream reply and tool state in order. Give a live permission request a stable focus and show its source, edit action and target. Use only the offered choices and bind the human answer to that exact request. Plain Enter or pasted content leaves it pending. A stopped, expired or resolved request stays distinguishable from an undelivered answer. [Host contract](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md#turn-and-approval)

![Streamed Codex reply with an Ask before editing prompt and the offered Allow once and Deny choices.](cli-images/04-permission.png)

Show child status and recent activity under the current parent turn. The human can inspect or stop a child through the current owner. A request to start or follow up with one goes into a draft for the agent. It takes effect only if the person confirms a Send and the admitted parent invokes the existing child route. The host exposes the same turn-scoped operations through its private coordinator commands and vendor-facing stdio MCP adapter. Show the authorized destinations on the preview when children are enabled. On Stop, distinguish stopping, stopped and unconfirmed cleanup.

![Sub-agent board with a done child, a working child and one that needs a human permission answer.](cli-images/05-subagents.png)

Open retained work without starting an agent. Keep recorded facts and claims attributable to their sources. Preserve unresolved citations, unavailable excerpts, retention and continuations. Reopen a saved conversation with a read. Continue it with a new, reviewed Send.

![A saved decision with citation and outline trail distinguishing an observed edit, a reported result and a missing witness.](cli-images/06-records-and-trail.png)

Keep `/send`, `/stop`, `/permission`, `/subagents`, `/feedback` and `/help` commands. Surface the existing Search and Preview in the palette. Wire Records and complete live sub-agent controls through the existing private operations where admitted. Tab and arrow keys navigate selections. Esc dismisses an overlay. Stop stays explicit. A busy composer can hold an unsent draft. Unknown slash commands return Help. Ordinary text and paste enter the draft. Every action has a keyboard path and text labels that work without color.

![Command palette with Workbench search, preview, Send, live controls, records, Help and feedback.](cli-images/07-command-palette.png)

The concept's twelve commands are a vocabulary study. Keep `/help`. Fold `/use` into client selection and `/status` into the scope and activity views. Put `/review` and `/resume` in records and conversation reopening. Use the existing `/permission` and `/subagents` wording for the proposed `/permissions` and `/agent` controls. Put Plan in the read-only workflow where supported. `/quit` follows owner close and cleanup. Defer `/skills` inventory, `/native` pass-through and `/model` controls as described above. [CLI parity](../cli-parity.md#run-and-supervise-a-turn)


## Realistic terminal renderings

These nine mockups show the same Harbor Ledger session at a single Cascadia Mono size. The console has 120 columns by 36 rows, with a separate tab bar above it. The narrow search view uses 80 columns and stacks search scope, results and the selected passage. The light preview shows the same packet and key hints as the dark preview.

The terminal display cannot reproduce the concept images' larger headings, sub-cell padding or pixel-thin frames. It uses bold at the same font size for hierarchy, whole cells for spacing and background fills, and box-drawing characters for borders. A block cursor and labeled keyboard actions show where the person can type or act. [Renderer and palette](cli-images/README.md#terminal-grid-renderings)

![Start in a dark terminal with project settings, read scope and index coverage.](cli-images/terminal/01-start.png)

![Search at 120 columns with indexed passages beside the coverage panel.](cli-images/terminal/02-search.png)

![Search at 80 columns with scope, results and the selected passage stacked.](cli-images/terminal/02-search-80col.png)

![Dark outgoing preview with the destination, prompt, pinned citation and byte count.](cli-images/terminal/03-outgoing-preview.png)

![The same outgoing preview in the light terminal theme.](cli-images/terminal/03-outgoing-preview-light.png)

![Conversation paused on Codex's pending edit permission.](cli-images/terminal/04-permission.png)

![Sub-agents for turn 08, with the release-note child waiting for a human answer.](cli-images/terminal/05-subagents.png)

![Decision D-17 beside the outline trail with observed, reported and missing evidence.](cli-images/terminal/06-records-and-trail.png)

![Keyboard command palette with Search selected.](cli-images/terminal/07-command-palette.png)

## Implementation plan

The integration baseline at `e98049ea71bed074854d010238e38aeae1e37155` includes the window and terminal owner, the behavior of the former line interface, the private child route, project reads and full-draft previews (`7fc5e5b74`), owner settings, retained reads, browser recording (`f039de92a`), and the scoring direction and Windows smoke inputs. These are source dependencies. Build, platform and install claims still belong to the main campaign. The installed naming cutover, end-to-end role coverage and future adapter qualifications are dependencies for the claims that use them. [CLI implementation notes](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/README.md) · [Workbench ledger](../ledger.md) · [Implementation plan](../implementation-plan.md)

| Phase and owner | Work and dependencies | Acceptance |
| --- | --- | --- |
| 0 · Confirm the surface — CLI and coordinator | Inventory commands, help, and supported flags from the real parser. Map each proposed control to a one-shot, terminal owner action or explicit gap. Identify the current installed pair and qualified platform/adapter rows. | No new semantic backend role. Table names the owner and route for each action. Missing dependencies appear as unsupported with a next action. |
| 1 · Console entry and local work — CLI, native read and packet owners | Bind the default and explicit console forms to the existing owner, and bind `--web` to the browser route. Move the terminal chat actions into the console, retire the chat parser route, and migrate its tests, Help, CLI reference and parity map. Implement project selection, Search, evidence and the palette over the existing project reads and Core packet freeze. | Both console forms reach the same owner. The web form opens the selected project in the browser. Existing one-shot dispatch and machine output retain their contracts. A keyboard-only user follows an indexed citation, changes a pin and inspects the complete preview. Local navigation starts zero agents. |
| 2 · Live turn — CLI and host owners | Bind confirmed Send, events, permission prompts, child inspection and Stop to the existing private owner and adapters. Use the child-route readiness and recording registration on the selected host. | A fake adapter captures one exact send and streams through approval, child-limits and Stop. Wrong owner, stale request, consumed confirmation, unauthorized destination, lost acknowledgment, EOF and panic settle through the existing refusal or cleanup path. |
| 3 · Records and service features — records, CLI, Help and scoring owners | Wire retained reads, record saves, trace, transfer, settings, contextual Help, feedback and scoring via canonical owner routes. Arm actions only as their service dependencies and qualified model/feedback configurations become available. | The same record IDs reopen in all admitted human surfaces. Private prose stays on its authorized route. The feedback pin and final public text are enforced. The console scores through one service instance or reports the unscored fallback. |
| 4 · Parity and qualification — independent QA, build and CLI owners | Use the four independent role fixtures and the matched binaries. Exercise a real terminal for each supported host, carry forward equivalent native and cross-surface checks and record capability gaps in Help and the ledger. Integrate the console before building the manual-test installer. | Verify the two console forms, browser launch, owner settlement and role results. Verify that the frozen candidate contains the console and exactly the two executable roles from decision 19. [Qualification selections](../cli-parity.md#parity-test-plan) |

### Acceptance details

- **Authority.** Instrument child-process starts across open, search, preview, record save, feedback preview, scoring and close. Only confirmed Send launches a selected parent. Disallowed or racing fifth child starts, copied locators, wrong process domains, stale permissions, changed destinations, and unverified target scope follow the host's actual refusals. Check both child Stop and whole-turn Stop. [Host contract](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md#children)
- **Data parity.** Compare full native results across the actual CLI, I2/VS Code, I3/browser and applicable MCP projections, including revisions, coverage, scopes, limits, omissions, continuations and failure/retry fields. Compare packet bytes, digest and receipt by independent fixtures and capture. Preserve the disclosure distinctions from decisions 8 and 21, the local HTTP protections of decision 25 and browser recording under decision 26. [Parity test plan](../cli-parity.md#parity-test-plan)
- **Terminal and scripts.** Exercise resize at 60, 80 and 120 columns, Unicode cell widths, bracketed paste, keyboard focus, monochrome operation and accessible inspection of a pending prompt in the console. Sanitize untrusted control sequences. Preserve prompt/final-state visibility through stream backpressure, and restore terminal modes and cursor on exit, interrupt and panic. Check typed non-TTY refusal with one-shot guidance, stable one-shot exits and undecorated NDJSON on separate stdout. Exercise `--web` through the existing browser route and ensure the removed chat selector receives usage.
- **Evidence and failure.** Run empty, missing-service, signed-out, stale-revision and streamed interruption cases. Reconnect reads retained state with any gap or uncertainty visible. Reopening never resends. Verify exact preview after trimming, oversized pins, omitted secrets, a destination switch and removed history. Prove the adapter's actual cleanup, permission behavior and enforcement separately from renderer tests. [Implementation plan](../implementation-plan.md#phase-6--install-qualify-and-hand-off)

### Risks

| Risk | Response |
| --- | --- |
| Drift between terminal and other clients | Keep one native operation and one admitted owner per action. Compare equivalent inputs and full results through production routes and test the text that the person sees. |
| Terminal text appears to answer a prompt or discloses private data | Separate input events from streamed text and sanitize control characters. Show choice confirmation in the private terminal. Retain only configured capture, keep pending choices private and warn about the destination of redirected output. |
| A provider update changes mode, auth or process behavior | Use the owner-approved actual executable and versioned capability evidence. Label missing or advisory support. Keep local work usable for every provider state and preserve uncertain outcomes. |
| A convenience feature creates a parallel control plane or store | Keep the renderer in the present client and use the existing host and record owners. Bring any new authority, contract or format to the applicable owner before coding it. |
| Rich display hides needed details or loses important events | Keep numbered choices and complete details available through keyboard navigation within the console. Coalesce repaint work only. Preserve permission, terminal and gap events plus native cursors. |

### Decisions for the user

| Decision | Recommendation |
| --- | --- |
| How far should the first console go? | Ship the local read → preview → confirmed Send → record loop with keyboard and monochrome support, Help, feedback and the existing admitted child and permission controls. Put advanced administration behind existing one-shots and Help until its console presentation is needed. |
| Should AIRK independently schedule, route, retry, delegate or approve? | Keep decision 2 and human answers. Ask the selected agent to delegate within an admitted turn. A wider orchestration or grant model would need a new authority, scope, persistence and security decision. |
| Should the console install and upgrade provider skills? | Keep the visible Workbench skill and defer a read-only inventory until adapter discovery is reliable. Keep native profiles under the user's control. A managed installation would need a separate ownership and update decision. |
| Should it offer native pass-through or persistent detached jobs? | Give native CLI instructions through Help. Keep console close bound to normal host cleanup. Consider an explicit native handoff only after a separate design shows trustworthy scope and process ownership. |
| When should the visual console be claimed on additional platforms? | Ship only the terminal and adapter capability rows exercised on their installed hosts. Keep the existing one-shots available where an interactive terminal or a specific adapter is unavailable. |

The seven images use fictional input and colors from the rendered Workbench frame, work cards and status palette. The [renderer and palette mapping](cli-images/README.md) document the image inputs and rerendering procedure.

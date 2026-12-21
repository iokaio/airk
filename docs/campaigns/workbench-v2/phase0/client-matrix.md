# Workbench v2 Windows client probes

WB-P0-HOST used base `3fd8f112d3b1cd09450bfbdd79aacdb3bf07c4bf` on
`tylerje/wb-host` on 1 December 2026 local time. Four clients returned the
synthetic attachment canary. Claude Code also relayed a file-write request
and accepted a denial. Codex authenticated, then timed out before producing
a handshake or a turn event. The Windows Job Object stopped all observed
members at each explicit stop, including descendants. This probe exercised
client processes. The Workbench host and browser owner lease still need
their 1C tests. Vendor resume paths and general outside-folder write refusal
were inspected and remain qualification cases.

Use the supported interactive protocol for approvals. Offer connected chat
only for capabilities the adapter has verified. The starting decisions are
automatic edits when available, Ask before editing as an option, and sub-agents
off with a default limit of four when enabled. Only a user-authorized turn
can start a model session. A continuing session can reuse that CLI.
[Decisions](../decisions.md)


## Workbench host candidate adapters

WB-2-GROK-AGY-ADAPTERS inspected the same installed Grok 1.0.98
(`11c359439e88`) and Antigravity 1.5.21 on Windows. This batch used only
version and help. Earlier live observations in this matrix remain their
own evidence. No startup, sign-in, model turn or profile mutation ran
against either installed client in this batch.

| Client | Installed interface and sign-in | Host decision |
| --- | --- | --- |
| Grok | `--help` exposes JSON and stream JSON print modes, `--resume` and `--continue`. `agent stdio --help` confirms local ACP. Fixed launch flags, including `--no-auto-update`, `--no-subagents` and `agent --no-leader stdio`, parse on this build. `grok login --help` confirms the manual sign-in command. | The prior ACP probe had no effective edit-mode observation. Print mode also reported a different mode from the requested one. Keep Workbench Send and Ask unavailable. ACP resume and live cancellation require qualification. The fixture verifies missing authentication and mode refuse before prompt, and the route never joins the normal shared leader. [Vendor CLI reference](https://docs.grok.com/build/cli/reference) · [Headless and ACP](https://docs.grok.com/build/cli/headless-scripting) |
| Antigravity | `--help` exposes `stream-json`, streamed input and `--conversation`. `acp --help` confirms stdio, per-session worker, terminal sandbox and `agy acp --login`. The vendor describes matching request/response permission prompts and ACP cancel, load and resume. | Prior ACP mode observation supports checking the actual mode. It did not establish an effective Windows native tool restriction or sub-agent-off policy with the normal profile. Keep Workbench Send and Ask unavailable pending that proof. Separate fake-client cases exercise streamed output, an owner denial, repeated permission refusal and the real Windows job drain. [Vendor ACP](https://antigravity.google/docs/ide/extensions/acp/) · [Headless and resume](https://antigravity.google/docs/cli/headless/) |

The fixture exercises shared Workbench transport behavior. It does not
qualify provider authentication, outbound route, tools or vendor process
lifetime. Version and help do not establish current sign-in. A correlated
ACP authentication error gets a fixed vendor-specific instruction in the
private owner view. The launch forwards neither sign-in commands nor
credentials. [ACP authentication](https://agentclientprotocol.com/protocol/v1/authentication)

## Current Workbench adapter status

The adapter inventory was checked on Windows x64 on 6 December 2026.
The following rows give the offered Workbench modes and the limits of the
observed Windows evidence. The Phase 0 rows retain their original observations.

| CLI version | Workbench permission modes | Limits |
| --- | --- | --- |
| Claude Code 2.1.330 | Full, Auto, Ask, Read-only | Ask uses the Workbench stdio approval relay. Auto uses restricted file tools. Native Agent and Task tools are excluded. Workbench-managed children need separate owner permission. |
| Codex 0.171.0 | Full, Auto, Ask, Read-only | Auto uses workspace-write with networking off. Ask starts read-only with a one-edit approval relay. Workbench children are unavailable. |
| GitHub Copilot CLI 1.0.121 | Full, Ask, Read-only | MAI Code 2 and a fixed tool list. Auto resolves to Ask. Read-only uses the read subset. Workbench-managed children need separate owner permission. |
| Grok 1.0.100 (`a43f92cc35ed`) | Windows Full access after risk acknowledgement | The guarded, signed-in ACP launch accepted `yoloMode`. Read-only, Auto and Ask refuse because the effective restricted mode is unavailable. Workbench-managed children are refused. The CLI starts with `--no-subagents`. |
| Antigravity 1.5.21 | Windows Full access after risk acknowledgement | Signed-in ACP started with `--dangerously-skip-permissions`. Read-only, Auto and Ask refuse because the native file tool wrote without requesting approval in the tested Default mode. Workbench-managed children and logical limits are unavailable. |

Both signed-in clients started Full-access Workbench turns in the private Windows
fixture. Their process trees drained and the retained Trail reopened. On the
first base, Antigravity passed active Stop and Grok's Stop ended uncertain.
After rebasing to the Decision 78 follow-up, Grok listed tools and returned a
cited read through the exact AIRK bridge. An active Stop cancelled the turn,
recorded a command exit and removed access to the bridge pipe. Antigravity's
read turn failed in the first follow-up. A later paired no-prompt replay
timed out before a reply with an empty MCP list. In the same fixture the
actual AIRK stdio descriptor opened an authenticated session, started the
guarded bridge and served tools/list. After an additional startup timeout,
Workbench raised Antigravity's admission budget to 45 seconds. The single
Windows follow-up received the session/new reply in 16.792 s, listed tools
and recorded a cited find_code read through the guarded bridge. Workbench
received no prompt acknowledgement in its separate 15-second budget. It
reported vendor_ack_missing, drained the process tree and reopened the
retained Trail. The landed-base follow-up recognized ACP tool progress as
acknowledgement. The session/new reply arrived in 16.438 s. The guarded
bridge listed tools, returned a cited find_code read, and the turn
completed with end_turn. The process tree drained and Trail reopened.
Replaying the copied locator after turn teardown failed at the Windows
pipe with error 2 and produced zero response bytes.
[Decision 80 follow-up](../ledger.md#6-december-2026--decision-80-private-bridge-follow-up)
· [Antigravity descriptor comparison](../ledger.md#6-december-2026--antigravity-acp-descriptor-comparison)
· [Antigravity live read attempt](../ledger.md#6-december-2026--antigravity-single-live-read-attempt)
· [Antigravity 45-second follow-up](../ledger.md#6-december-2026--antigravity-acp-startup-timing-and-45-second-budget)
· [Antigravity natural completion and revocation](../ledger.md#6-december-2026--antigravity-tool-progress-and-prompt-acknowledgement)

The picker runs an account-only command for Claude Code and Codex. It reports
the other clients' version and effective Workbench capability. A vendor login
instruction follows a correlated authentication refusal. See the
[qualification receipt](../ledger.md#6-december-2026--decision-79-windows-agent-qualification)
and the [Workbench host contract](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md).

The picker keeps its last observation until an explicit refresh. Status checks
send no model prompt. See the [Workbench host contract](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md)
and [Codex startup evidence](codex-hang.md).

## Clients and transport

| Client and installed executable | Send the frozen prompt and attachment | Read the result |
| --- | --- | --- |
| Claude Code **2.1.330**. `C:\Users\tdotn\AppData\Roaming\npm\claude.ps1` resolves to `C:\Users\tdotn\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\bin\claude.exe`. | **Integrated.** `-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages`. Send a `type:user` NDJSON message with ordered text blocks for prompt and attachment. `--replay-user-messages` echoed the fixture on stdout with the assigned session ID. One-shot `-p` also supports text and single JSON output. | Accumulate `stream_event` deltas, reconcile the final assistant message, and finish on `result`. Inspect error fields and the terminal reason. [Claude CLI reference](https://code.claude.com/docs/en/cli-reference) |
| Codex **0.171.0**. `C:\Users\tdotn\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe`. | **Inspected.** `exec --json --ephemeral -` reads a text prompt and inline attachment from stdin. App-server over stdio uses `initialize`, `initialized`, `thread/start` and `turn/start` with ordered text inputs. `--image` and app-server image input are separate paths for images. | Exec emits `item.*` and `turn.completed` JSONL. App-server emits `item/agentMessage/delta`, `thread/tokenUsage/updated` and `turn/completed`. **Unavailable in this launch context.** Offer Open in terminal and Copy verified prompt and attachment until the foreground adapter answers. [Codex exec](https://learn.chatgpt.com/docs/non-interactive-mode), [App-server protocol](https://learn.chatgpt.com/docs/app-server) |
| GitHub Copilot **1.0.118**. `C:\Users\tdotn\AppData\Roaming\npm\copilot.ps1` invokes Node at `C:\Program Files\nodejs\node.exe` with `C:\Users\tdotn\AppData\Roaming\npm\node_modules\@github\copilot\npm-loader.js`. The loader starts `C:\Users\tdotn\AppData\Roaming\npm\node_modules\@github\copilot\node_modules\@github\copilot-win32-x64\copilot.exe`. | **Integrated.** `-p <prompt plus inline attachment> --output-format json --stream on`. The separate `--attachment <path>` supports native documents/images in print mode and was inspected. `--acp` initialized over stdio and advertised image and embedded context. Start `session/new` for a new ACP session, then send text blocks or an accepted resource in `session/prompt`. | Print emits `assistant.message_delta`, `assistant.message`, usage checkpoints and `result`. ACP uses `session/update` and a `session/prompt` response. Authenticated ACP prompts still need testing. [Copilot CLI reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference), [Copilot ACP](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) |
| Grok **1.0.98** (stable `11c359439e88`). `C:\Users\tdotn\.grok\bin\grok.exe`. The dispatch named 1.0.97. | **Integrated.** `--prompt-json` accepted text content blocks and `--output-format stream-json --include-partial-messages` returned incremental output. `-p/--single`, `--prompt-file` and other structured output modes are listed in help. `grok agent --no-leader stdio` initialized ACP without a turn and advertised image and embedded context. | Assemble the headless deltas and reconcile with the full assistant message and `result`. For ACP, stream `session/update` until the matching `session/prompt` response. Authenticated ACP prompts still need testing. [Grok headless and ACP](https://docs.grok.com/build/cli/headless-scripting) |
| Antigravity **1.5.21**. `C:\Users\tdotn\AppData\Local\agy\bin\agy.exe`. The dispatch named 1.5.20. | **Integrated.** `agy acp --stdio --process-per-session` accepted `initialize`, `session/new` with the exact throwaway cwd, and `session/prompt` with two text blocks. ACP also advertised image and embedded context. Inspected headless alternatives are `-p` and `--input-format stream-json --output-format stream-json`. Headless stream input accepts text blocks. | ACP emitted `agent_message_chunk`, `usage_update` and `end_turn` with token usage in the prompt response. Headless uses `step_update` and `result`. [Antigravity ACP](https://antigravity.google/docs/cli/acp), [Antigravity headless](https://antigravity.google/docs/cli/headless/) |

The canaries used synthetic inline text as the attachment. Binary, image and
resource paths were advertised or documented. An adapter with only the verified
text lane can offer a text attachment preview or Copy attachment. It must show
the capabilities in effect before Send. For unobserved hooks and incomplete
streams, show recording gaps and offer the vendor transcript where available.

## Billing, history and recording

| Client | Destination and billing visibility | Fresh or resumed session and recording |
| --- | --- | --- |
| Claude Code | **Integrated.** Anthropic first-party inference through a Claude.ai Max login. Auth status and startup agreed on the route. `result` reports token usage and model cost with `costBasis:list`. Display estimates and route separately from subscription charges or quota. | Fresh by default. `--resume <session-id>` reopens a saved vendor transcript, `--continue` selects the latest, and `--fork-session` creates a fork. `--no-session-persistence` was used in the probes. `--include-hook-events` and the SDK expose lifecycle and permission callbacks. The default local transcript store is under `~/.claude/projects`. [Session and permission behavior](https://code.claude.com/docs/en/how-claude-code-works), [SDK permissions](https://code.claude.com/docs/en/agent-sdk/permissions) |
| Codex | **Integrated auth status, unavailable turn result.** `codex login status` reported ChatGPT. The app-server can expose account and rate-limit data through `account/read` and `account/rateLimits/read`, with token events during a turn. OpenAI's ChatGPT route differs from API keys, cloud providers and custom endpoints. Show “ChatGPT signed in · turn usage unavailable” for this receipt. | `exec resume <id>` or app-server `thread/resume` loads Codex history. `thread/fork` creates another thread. Use `--ephemeral` or an ephemeral thread for fresh vendor history without persisted turns. The app-server exposes item, token and hook events depending on version and configuration. No live turn events were witnessed here. [Codex app-server](https://learn.chatgpt.com/docs/app-server) |
| Copilot | **Integrated.** GitHub Copilot subscription route using the existing `gh` OAuth fallback. First-party Copilot response had `isByok:false`, model `mai-code-2`, and an OpenAI model-provider leg in the usage event. `--usage-output-file` reports AI credits, premium requests and token statistics. BYOK has a separate destination and billing route. | Start fresh with no resume flags. Pass an explicit `--resume=<id>` or use ACP `session/load` where supported and confirm the resulting cwd. The print run wrote local session state into the isolated Copilot home. ACP and GitHub hooks expose further tool, session and permission events. Workbench should report any recording omissions when only a subset is available. [Copilot authentication](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/authenticate-copilot-cli), [GitHub hooks](https://docs.github.com/en/copilot/reference/hooks-reference) |
| Grok | **Integrated.** `grok models` showed an active grok.com login and default `grok-4.7` after the user signed in. The startup frame in the actual turn confirmed `apiKeySource:login`. This packet ran no login command. The xAI/Grok result reported token counts, with no actual subscription charge in the receipt. `grok usage` can inspect allowance or a persisted session`s usage. | Fresh by default. `--resume <id>`, `--continue`, `--session-id` and `--fork-session` are available. The default store is `~/.grok/sessions`. ACP advertised pre-tool, stop and subagent-stop hooks. It also advertised optional extra context on hook responses. Workbench recording should leave those context additions disabled under decision 9. [Grok session and hook reference](https://docs.grok.com/build/features/hooks), [Headless sessions](https://docs.grok.com/build/cli/headless-scripting) |
| Antigravity | **Integrated.** The ACP session reported Google AI Ultra and the default `gemini-4-hydrogen-high`. Google Antigravity is the destination for this route. Separate OAuth business, Gemini API key and Google Cloud ADC routes were advertised. Report the plan and returned token counters. Link to vendor credits for quota or cost details. | Fresh `session/new` or headless launch without continue flags. ACP advertised load, resume and close. Explicit headless continuation uses `--conversation <id>`. The live ACP probe wrote conversation state under its isolated profile. Google hooks and ACP updates expose lifecycle and tool activity. [Authentication](https://antigravity.google/docs/install?tab=ide), [Antigravity settings](https://antigravity.google/docs/settings) |

## Editing, approval and filesystem boundaries

| Client | Automatic and Ask before editing | What to show when a capability is unavailable |
| --- | --- | --- |
| Claude Code | Start `--permission-mode acceptEdits` for automatic ordinary edits. Start `manual` for Ask. For print streaming, the host must initialize the SDK control channel and use `--permission-prompts host --permission-prompt-tool stdio`. **Integrated:** `can_use_tool` delivered the proposed `Write` and path, the host returned a denial tied to its request ID, and the fixture stayed absent. `--restricted` scopes built-in file tools to working directories and removes code-running tools. General Windows shell filesystem containment was unverified. | If control handshake fails, show “Edits requiring approval are blocked” and offer Open in terminal. Label the intended folder separately from any enforced restriction. [Claude permissions](https://code.claude.com/docs/en/agent-sdk/permissions) |
| Codex | Use an app-server `workspaceWrite` policy with human `on-request` approvals for in-folder automatic edits. Evaluate `readOnly` plus per-request file-change approval for Ask. It requires a regression covering every enabled mutation path and rules that could bypass a prompt. Relay `item/fileChange/requestApproval`, `item/commandExecution/requestApproval` and other typed requests by ID. Codex documents OS-enforced sandbox paths when the relevant backend is ready. Same-user Windows enforcement needs a qualified backend such as MXC and an outside-folder refusal test. | Offer Open in terminal now. A future read-only alternative can show proposed edits in text when interactive edit approval is unsupported. Expose the actual sandbox policy and allowed roots once verified. [App-server approvals](https://learn.chatgpt.com/docs/app-server#approvals), [Codex Windows sandbox](https://learn.chatgpt.com/docs/windows/windows-sandbox) |
| Copilot | Print cannot ask. `allow-tool` can preapprove only edit tools or paths matching vetted rules, and the adapter must test the actual edit tools and path rules before offering automatic edits. Use ACP `session/request_permission` for human replies with offered option IDs. Headless flags `--allow-all-tools`, `--allow-all-paths` and assisted approval cover broader decisions and need separate user authorization. Copilot describes file tool path checks and a separate OS-level shell sandbox. Full Windows boundary was unverified. | Offer terminal approval or disable write-capable tools when ACP approval is unavailable. Report “Intended folder · enforcement unavailable” if the sandbox path cannot be confirmed. [Copilot ACP and permissions](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server), [CLI command reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) |
| Grok | Installed help exposes `acceptEdits`, `default`, `auto` and `dontAsk`. The headless test requested `plan`, but the init frame reported `default`. Treat that mapping as unverified. ACP is the candidate for a per-request permission relay. The vendor documents a separate TUI file-edit gate and Linux/macOS OS sandboxes. No Windows outside-folder enforcement was established. | Show the effective mode or “Edit mode unverified”. Offer terminal approval or proceed with read-only tools when the ACP edit gate cannot be verified. Label the folder as intended. [Grok permissions](https://docs.grok.com/build/features/permissions), [Grok sandbox](https://docs.grok.com/build/features/sandbox) |
| Antigravity | **Integrated discovery.** ACP advertised `accept-edits` for ordinary workspace edits, `default` to ask according to permission settings, `auto` and `plan`. Select the offered mode with `session/set_mode` or the advertised mode configuration option and confirm the effective mode. Headless `--mode accept-edits` auto-accepts ordinary workspace edits. Headless soft-denies tools that require human decisions and may exit zero. ACP is the approval path to qualify with `session/request_permission` and the offered options. The terminal sandbox and the native file tool policies are separate. Neither was exercised outside the intended folder. | Offer ACP approval when qualified or terminal approval otherwise. Display soft denials in the result. Show the reported mode and enforcement separately, including fallback from an unavailable `auto` mode. [Antigravity permissions](https://antigravity.google/docs/permissions?tab=cli), [Terminal sandbox](https://antigravity.google/docs/sandbox-mode?app=antigravity) |

## Recommended 1C contract

- Give each browser page or VS Code panel an owner lease. `airkctl workbench open`
  creates the temporary host. The service holds no CLI tree. Pin the intended
  cwd, vendor route, executable/version, and effective permissions at admission.
  Keep the read scope and indexed revision independent of that cwd.
- Bind the Workbench conversation, click/request ID, vendor session, vendor
  turn and process owner separately. Persist an admission receipt before
  dispatch. Freeze prompt and redacted evidence bytes once. Declare the actual
  destination before Send. Opening a fresh vendor session is the default.
  Resuming requires the exact stored vendor ID and binding. Flag vendor history
  that the user cannot preview, and allow a fresh session with curated history.
- Keep admission, vendor acknowledgment, streamed output, waiting for approval,
  and terminal outcome distinct. ACK of a message is evidence of receipt,
  not proof of completion. Resume reading events with a bounded cursor and
  show explicit gaps. A lost send acknowledgment produces one uncertain turn.
  Reconnect never sends that turn again. Show “Delivery uncertain” and preserve
  any observable outcome for the existing request.
- Report permission requests only from the active vendor session and turn.
  Carry the provider request ID, target path or action, and offered responses.
  A decision expires on owner loss or turn end. Preserve received, answered,
  rejected and resolved as separate observations. Unsupported approvals leave
  the tool denied or prompt the user to continue in the terminal.
- Reuse the process foundation's Windows `ChildJob` atomic guarded spawn and
  job drain, Unix process-group containment and client owner observation. Use
  one containment owner per host or active cancellable session. Test a nested
  vendor helper and a second simultaneous window. Stopping the first must
  settle its job while the second still streams. Test sudden owner exit,
  guarded startup, rejected assignment, blocked I/O, abort during approval,
  graceful cancellation, and bounded force-stop. Report “Stop unconfirmed”
  when the OS cannot confirm drain. Keep capacity reserved while ownership is
  uncertain. [Windows process owner](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-process/src/child_job_named.rs),
  [Client owner observation](../../../../crates/airk-process/src/client_owner.rs)
- Discover subagent controls per launch. Use a vendor-tool or session control
  that demonstrably disables spawning when unchecked. Candidate controls include
  Claude's `Agent` tool deny and SDK subagent events, Codex's multi-agent
  feature and concurrent-thread configuration, Copilot task tools, Grok
  `--no-subagents`, and Antigravity agent tooling/configuration. Verify that
  agent teams, workflows and other spawn paths respect the same policy.
  When enabled, enforce a starting limit of four logical children and bind
  each to the parent turn, its adapter and its owner. Windows job member count
  includes unrelated helper processes within that job and cannot implement
  this limit. Manage children through scoped `airkctl workbench agent` commands.
  If a client cannot enforce off or an enabled limit, show it as unsupported
  and block modes that would violate the chosen setting.
- Keep trustworthy observations in the outline by default. Include full text
  only under the user's recording choice. Distinguish tool proposals, native
  decisions, observed effects, reported cost, missing metering and cleanup.
  Use hooks for recording without adding context. When vendor state cannot be
  contained or a transport uses an existing external daemon, show the actual
  owner and qualify shutdown separately before offering a stop guarantee.

## Receipts and coverage

The checked PowerShell execution matched `TYAI\tdotn`, the current-session
Explorer SID and token default owner
`S-1-5-21-3678370870-3858642417-826968105-1002`. The first temp probe file
was audited for that owner. No AIRK MCP binding was available, so contract
navigation used local files. The Phase 0 ceiling was USD 3, recorded in the
coordinator ledger before the first inference attempt. Only synthetic input
was provided to model turns. All client working directories were beneath
ignored `temp/wb-host-probe/`. The provider profile remains the vendor's
responsibility. Grok used the existing same-user profile and custom leader
socket. Claude used its existing same-user configuration with transcript
persistence disabled. Copilot and Antigravity used isolated local turn
state with existing account authentication. No AIRK index operation or Cargo build ran. Copilot's tgrep indexer was
explicitly disabled for its connected probes. An early launcher used its cwd
as the Git discovery ceiling. Verification showed that Git needs an ancestor
ceiling, so the checked runner now uses the probe parent and refuses a found
Git root. The early launches covered help, auth, initialization and the
Claude read-free fixture with no built-in tools or MCP servers.

| Check | Observed result |
| --- | --- |
| `python -B scripts/dev/workbench-probes/probe.py --cwd temp/wb-host-probe/fake --self-test` | **Unit-tested, 2 checks.** Normal fixture result in 0.163 s. Explicit stop in 0.271 s. All five observed handles signaled, including the explicitly announced fake CLI, child and grandchild plus bootstrap processes. Final harness rerun passed both checks in 0.94 s wall time. |
| `<client> --version` and `<client> --help` for all five | **Inspected, 10 exits 0.** Version elapsed Claude 0.143 s, Codex 0.154 s, Copilot 0.408 s, Grok 0.141 s, Antigravity 0.279 s. Help 0.298, 0.273, 0.332, 0.252 and 0.280 s respectively. |
| `claude --safe-mode auth status --json`, `codex login status`, `grok --leader-socket <run-socket> models` | **Integrated, 3 exits 0.** 0.433, 0.302 and 0.756 s. Claude and Grok retain selected route facts. |
| `copilot --acp` and `grok --leader-socket <run-socket> agent --no-leader stdio`, each stopped after initialize | **Integrated, 2 explicit stops.** Four Copilot job members and three Grok members signaled. 2.786 s and 0.383 s respectively. Resumed history and edits were outside this handshake. |
| `agy acp --stdio --process-per-session`, stopped after initialize and after a real prompt | **Integrated.** Initialize stop observed three members in 0.294 s. The live prompt stop observed eight in 5.446 s. The first attempt to open a session with absolute profile directory flags returned an error before sending any prompt in 0.453 s. A profile path relative to the Windows user directory and an application subdirectory resolved inside the next probe root. |
| `codex app-server --stdio` and `codex app-server --listen stdio://` | **Unavailable, 2 timeouts.** No initialize reply at 15.043 s and 18.041 s respectively. Three observed members signaled in each job. The separate `codex app-server --print-startup-config` returned configuration, exit 0 in 0.194 s. The adapter owner needs to diagnose the stdio startup path before enabling this client. |

### Model attempts and reported usage

Commands below omit the resolved probe paths and inert message text where those
are already captured by the private `receipt.json`. The result column preserves
reported fields, including absent usage. Claude uses `--max-budget-usd 0.25`
per run. Only the three listed Claude prompts were submitted. The other routes
used their subscription default models.

| Receipt directory and command | Result and elapsed | Reported usage |
| --- | --- | --- |
| `claude-haiku-stream` · `claude -p --model claude-haiku-5-5 --input-format stream-json --output-format stream-json --verbose --include-partial-messages --replay-user-messages --safe-mode --restricted --strict-mcp-config --tools "" --permission-mode acceptEdits --permission-prompts none --no-session-persistence --max-turns 1 --max-budget-usd 0.25` | **Integrated.** `WB-CANARY-41`, exit 0 in 3.118 s. | 2 input, 2,726 cache creation, 649 cache read, 54 output including 43 thinking. USD 0.00057889 list estimate. |
| `claude-edit-deny` · same stream, restricted to `Write`, `--permission-mode manual --permission-prompts host --max-turns 2`, without partial or replay flags | **Integrated denial, unavailable relay.** Vendor denied `Write`, output `DENIED`, and the file stayed absent. No permission frame was emitted without the SDK control setup. Terminal result in 3.244 s, then the open control pipe timed out and three handles signaled at 45.039 s total. | 4 input, 3,143 cache creation, 5,252 cache read, 140 output. USD 0.00075152 list estimate. |
| `claude-edit-relay` · same manual launch plus `--permission-prompt-tool stdio` and an SDK `initialize` request before the prompt | **Integrated.** Host received `can_use_tool`, replied deny to the matching request ID, received `DENIED`, confirmed the file stayed absent and stopped all three live job members in 5.032 s. | 4 input, 1,467 cache creation, 6,856 cache read, 140 output. USD 0.00043236 list estimate. |
| `codex-exec-stream` · `codex exec --json --ephemeral --ignore-rules --skip-git-repo-check --sandbox read-only -` with project docs, notify, hooks, MCP and multi-agent disabled and DB/log outputs redirected | **Unavailable.** No events at 45.051 s. Job closed and all observed members exited. Delivery unknown. | No usage reported. Count this as a potentially submitted prompt. |
| `copilot-print-stream` and `copilot-print-canary` · `copilot -p <text> --output-format json --stream on --usage-output-file <path> --max-ai-credits <2 or 30>` | **Integrated refusals.** Minimum cap is 30 AI credits. At 30, isolated profile with child process spawning disabled lacked authentication. 0.779 s and 1.165 s. | First refused during argument parsing. Second reported 0 premium requests and 0 ms API duration. |
| `copilot-gh-canary` · `copilot -p <text> --output-format json --stream on --usage-output-file <path> --max-ai-credits 30 --no-auto-update --disable-builtin-mcps --no-custom-instructions --sync-session=off --disallow-temp-dir --available-tools airk_probe_no_tool` | **Integrated.** Allowed the authenticated `gh` fallback, passed the saved default through isolated launch settings, observed `mai-code-2`, `isByok:false` and no tools. `WB-CANARY-43`, exit 0 in 3.454 s. | 3,329 input, 10 output, zero cache read/write and reasoning tokens. 168,950,000 nanoAIU and one premium request. No billed USD in the receipt. |
| `grok-stream` · `grok --leader-socket <run-socket> --output-format stream-json --include-partial-messages --no-subagents --no-memory --disable-web-search --permission-mode plan --max-turns 1 --tools "" --prompt-json <blocks>` | **Integrated streaming, unverified mode.** `WB-CANARY-44`, model `grok-4.7`, init mode `default`, exit 0 in 7.487 s. | 16,412 input, 349 output, 1,664 cache read, 0 cache write, 343 reasoning. No billed USD in the receipt. |
| `agy-acp-relative` · `agy acp --stdio --process-per-session --include-default-customizations=false --gemini-dir <user-relative isolated root> --app-data-dir antigravity-cli --log-file <run-log> --disable-telemetry` | **Integrated.** `WB-CANARY-45` via `session/prompt`, default `gemini-4-hydrogen-high`, explicit job stop at 5.446 s. | 14,459 input, 56 output with 48 thought tokens reported, 0 cache read/write, 14,515 total. No billed USD or credits in the response. |

Claude reported USD 0.00176277 at list rates across the three prompts.
Subscription token and credit counters from the other vendors have separate
units. Codex's unacknowledged attempt has unknown usage.

`pwsh -NoProfile -File scripts/check-repo.ps1` reached a baseline broken link
in `docs/history/campaigns/bearing/FAILURE.md` (`../codex-analysis/`). The broken link is outside
this packet. Scoped output ownership, script parsing, whitespace, local links, and both
fixture checks passed. The AGENTS and CLAUDE hashes matched. The final fixture
run took 0.585 s wall time. The repo check exited 1 in 6.537 s tool wall time.
The user-owned Grok session audit covered 18 paths. Cleanup removed the stopped
Copilot initialization run's 305,155,735-byte disposable package cache and
retained 34,888,485 bytes under the ignored probe root. The disk check after
cleanup observed 1,965,419,986,944 bytes free on C:.

The next execution step for 1C is to connect the verified Claude control
exchange to a gated `airkctl workbench open` process owner, then qualify ACP
permission responses and outside-folder refusals against each enabled vendor
route. Diagnose the Codex app-server startup separately. See the
[probe harness](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/scripts/dev/workbench-probes/README.md).

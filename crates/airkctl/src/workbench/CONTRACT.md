# Workbench agent lifecycle

Trim disconnects the terminal turn console, child execution commands and
native editor turn dispatch. The existing native owner framing still carries
feedback, and the editor session still handles scoped reads, record custody
and cancellation. Browser helper behavior is tracked by the browser caller
and service slices. The Windows foreground case witness retains its own
recording listener requests.

The lightweight client owns the temporary Workbench agent host. Under
decision 19 its installed host entry is `airk workbench open`. The source
crate is `airk`, and the built binary uses that name until the rename
lands. Browser page helpers and VS Code panels enter through the same host.
The VS Code UI ships inside the VSIX and reaches the service through the
client and this host. The foreground terminal on Windows, Linux and macOS
opens the same native host with its live W4 selection. The resident
`airksvc` owns no agent, descendant,
approval target or process handle.
The [I2 contract](../contract/CONTRACT.md#workbench-lifecycle) owns the private
messages and their negotiation. [Workbench decisions](../../../../docs/campaigns/workbench-v2/decisions.md)

## Local scoring controls

`airk scoring` forwards each operation to the authenticated
native owner pipe. Status presents the service's scoring status in full.
Provision, import, cancel, recover and remove carry the explicit expected
configuration revision and profile digest. The client has no model loader
or cache access and reports native refusals. I2 refuses this command group
and raw scoring control requests. [Scoring contract](../../../../docs/campaigns/workbench-v2/scoring-contract.md)

## Opening a saved citation

`airk --root <source-root> citation snapshot --known-hash <sha256> --path=<path>`
opens the source-relative path through pinned, no-follow directory and file
handles. It reads up to 1 MiB of UTF-8 text and returns a JSON `content`
field only if the bytes match the recorded citation hash. The editor opens
those verified bytes in a read-only document at the cited line.

## Identity and send

| Identity | Scope and use |
| --- | --- |
| Conversation | AIRK identity for the conversation and its bound root and read scope. A fresh vendor session or different adapter can continue it. |
| Click | One human-authorized send within a conversation. The pair identifies one logical turn across replies, retransmitted requests and reconnects. |
| Request | I2 frame correlation only. A later read can use a new request ID without authorizing another turn. |
| Vendor session and vendor turn | Opaque, adapter-scoped identities captured from positive vendor evidence. They may be absent or arrive after admission. Never substitute the click or infer a vendor turn from a session ID. |
| Process owner | Fresh AIRK identity for the turn's exact native containment and its observed launcher. A PID is diagnostic. Possession of the ID confers no authority. |
| Human owner | Fresh identity for one live browser page or VS Code panel, or verified native terminal console. The host returns this generation as `hello.owner_id`. The generation is distinct from the service's read-scope window, browser process and turn process owner. |

At Send, confirm the bound human owner. Pin the 1B `packet_sha256` and
packet identity, intended write folder, the canonical 1A
`ScopeSelectionObservation.scope_identity` (`Sha256Digest`, 64 lowercase hex
characters), resolved executable, adapter version, destination and effective edit mode
in the receipt. Pin the turn kind and history mode, including the approved
vendor session ID on resume. Revalidate that binding before vendor dispatch. The admission owner supplies
the approved 1B request, the captured and current 1A publication bindings,
and the exact qualified origins from the native reads. The host compares both
bindings during prepared admission. A scope or authority change refuses with
`workbench_scope_changed`. Under decision 69, an index whose publication
changed or could not be checked produces a typed snapshot warning naming the
affected index. The person can send the same preview or refresh it. A preview
of retained evidence gives each included citation its own snapshot warning
when it differs from the observed publication or cannot be verified. A final
I2 observation after the claim reports a transient publication failure with
the admitted turn and keeps the exact packet. Compare the whole
submitted request to the approved preview and validate its canonical attachment,
digest, scope, origins, destination and working folder before reserving the turn. Standalone
open requires a verified owner handoff to supply that context.
Fresh vendor history is the default. A resume requires the exact adapter
and vendor session binding, eligible history, and a visible choice before Send.
Record unpreviewable vendor history and offer a fresh session with curated
history. The trusted bridge gives each click its stable ID and binds it to
this live owner generation. Admit at most one active turn per conversation.
That turn stays active through process settlement. Advertisement of an
adapter, a selection change, a permission reply,
a replay read or a resumed page never sends a prompt.

The terminal command palette searches the existing foreground command list. Choosing a match stages editable text in the composer. Selecting a project or ranked passage opens the same native read as numbered entry. F2 submits a typed command or confirmation. On Confirm Send, Enter also submits the exact typed SEND challenge. Empty Enter cancels, and pasted text cannot confirm a send. The full native result remains available in the terminal and on the separate JSON lane. Idle scope refreshes leave the composer, palette filter and queued keyboard input intact. The screen and JSON lane report scope loss immediately. Subsequent commands use the current scope and Search page. Only a human submission runs a typed command. The terminal reads the keyboard also while a command runs. It judges pasted text by the time between the arriving records, so commands typed meanwhile run afterwards in order, and a paste stays text. On Windows the console marks no paste, so reading it only between commands would turn typed commands into prompt text (UT-046). A command refused before it runs returns to the composer alone, with the reason shown. A slash typed next starts a new command in its place, so two commands never join. Numbered commands typed against a replaced Search list are still refused until the person submits them again. Across automatic and manual reconnect, the editor retains the composer and the active palette filter. Recovery applies buffered text edits to the focused field in order, including edits received during re-admission. Actions received while disconnected are discarded. The displayed retry and quit keys still control recovery. F8 stops a running turn from every view, also with the Actions list open. While disconnected it keeps the draft and the session, says that a running turn cannot be stopped until AIRK reconnects, and is never sent later.

A numbered `/record` read uses the listed record's index and reference under the current project and catalog revision. From a multi-index selection it uses a temporary one-index read grant and keeps the console's selection.

The terminal's `/search` uses the same default 8,192-byte passage budget as `airk search` across pages. Its JSON lane retains the complete native response, including text, citation ranges and truncation.

The terminal's draft and skill commands edit the current local snapshot.
Each accepted change gets a fresh revision and invalidates the previous
review. The active turn keeps its captured request and cursor. Evidence
edits use Core's origin and UTF-8 trim validation, and native preparation
rechecks origin admission. Release instructions come from the same Help
paragraphs as the browser picker.

An admitted terminal Send consumes one
`airk.workbench.admission-claim/1` through the native issuer. The claim
`owner_generation` equals the submitting owner's `hello.owner_id` and
binds the confirmed conversation, click, preview and route. A preview file,
redirected stdin, PID, same-user SID, W1 lease and W4 lease convey no claim
authority. Keep the claim and locator off stdout, including NDJSON. A
matching repeated click on the original live owner can observe its existing
receipt. If the host is lost after consumption, the issuer cannot reissue the
claim. A missing receipt leaves the outcome unknown.

Publish one admission receipt and fence the attempt before releasing input to the
vendor. Receipt or fence failure refuses before dispatch. A transport may
lose the reply, so a matching click and frozen binding
returns the existing observation. The same click with changed frozen input or
authority refuses `workbench_click_conflict`. The actor serializes admission
with stop and owner loss. A stop before the send fence can prove no vendor
dispatch. Once the fence is crossed and acknowledgment is missing, incomplete
transport evidence leaves a single uncertain turn. No retry, reconnect or
restart resends it. A later verified observation can reconcile that same turn.
The host observes outcome unknown when its prior send fence cannot be resolved.
Keep enough bounded admission metadata to reject repeated clicks after event
eviction. Refuse a new admission at capacity while an older click can still
be submitted by its owner.
Any durable receipt or restart reconciliation uses the 1D owner. This contract
introduces no persisted format and provides no cross-restart replay guarantee
until that owner is available. A replacement host has no dispatch authority
for a click minted by the prior owner.

### Decision 69 refusal inventory

| Check | Classification and required outcome |
| --- | --- |
| Changed, unpublished or unobserved member after Preview in the native admission, browser helper or I2 broker | Freshness. Return the affected index identities and status for the choice to Send anyway or Refresh preview. Keep the same frozen request for Send anyway. |
| Console or editor rechecks of a retained citation against the latest publication | Freshness. Show the recorded revision and classify the current observation. |
| Changed selection, expired grant, mismatched project or folder, or invalid preview binding | Authority or integrity. Refuse before releasing frozen bytes. |
| Substituted packet, malformed locator, privacy screen, process owner or replay failure | Integrity or privacy. Preserve the refusal. |
| New search, live content read or continuation against a moved or unobserved publication | Read integrity. Require the live read's existing provenance and scope. |

## Turn and approval

| State | Evidence |
| --- | --- |
| `admitted` | The host accepted a new frozen click and assigned its receipt. |
| `acknowledged` | The adapter received a matching vendor acknowledgment or an attributable vendor event proving acceptance. A successful pipe write is insufficient. |
| `streaming` | Attributable user-visible output or activity arrived. Correlated output may establish acknowledgment first. |
| `waiting_for_approval` | The adapter observed a complete permission request bound to this live turn. |
| `terminal` | A final observation established `completed`, `failed`, `cancelled` or `refused`. Stop has its own status. |
| `uncertain` | Delivery or completion lacks a trustworthy witness. Keep the original admission and last known state. |

A terminal observation does not imply the process owner has drained. Conversely,
a drained job does not establish vendor delivery, undo an edit, or establish a
model outcome. Preserve both observations. An already known terminal result
survives cancellation or report-delivery failure. Reconcile an uncertain turn
only with a matching terminal witness. Stream gaps stay visible after replay.

Start ordinary edits in the configured client's automatic edit mode where it is
available. For **Ask before editing**, require the effective ask mode and a
verified interactive permission relay. Otherwise expose the actual availability
and offer safe read-only work or continuation in the terminal. Never replace
Ask with automatic approval. Read only is available for the conversation whenever the selected agent
supports it, even with a saved editing permission. The choice survives project
and folder changes and reconnects. It cannot be saved as the default and does
not carry a Full access acknowledgement or approval to another scope.
Propose Options and Help use `read_only` turns.
These admit no edit tools, write approvals, or children. If the selected
adapter cannot enforce these conditions, the host refuses the send.
Ordinary Help navigation starts no process. A cwd is an intended write folder. A separate
enforcement observation requires platform and adapter evidence. No path rule
silently expands when the vendor asks for more access.

The release `Help chat` skill selects a stricter policy than an ordinary
read-only turn. The console, local browser helper, and editor use the same
native Preview, claim, Send, read, and Stop path. Preview requires fresh
history, disabled project context, and no draft history or evidence. Send
independently verifies the frozen packet and rejects attachments, prior
history, and child authority. The working folder and selection remain part
of owner admission.

The Claude lane uses bare, restricted startup with an empty built-in tool
list, strict MCP configuration, and `dontAsk`. It requires a configured
Anthropic API key and may incur API usage charges. The only registered MCP
server is SDK-local: the private stdio relay exposes `airk_help` with one
topic argument and invokes canonical I1 Help with an unselected scope. It
gives the vendor no service locator or grant and never delegates a command.
The host requires the executable version in the initialize reply
(Claude Code 2.1.296 or a later 2.1 patch) and the exact connected MCP roster
with SDK provenance before sending the question. It checks the runtime init
inventory and drains on an unexpected server, tool, plugin, or permission
request. The relay verifies the reply's release source, version, and topic
before serializing it on the bounded vendor pipe. Owner closure and scope
revocation stop an active Help turn and discard a pending reply. `EndConversation` is
the vendor's lifecycle tool. Codex, Grok, Antigravity, and other clients
return `workbench_help_read_only_unavailable` until their adapters can
enforce the complete Help policy.

Only the human who owns the bound page, panel or terminal console
can answer. The host maps its permission ID to the exact current vendor
session, turn, process owner, vendor request ID
and offered option IDs. Surface `target_path`, the bound `target_root`, and
`outside_write_root` from the host comparison. A null comparison does not
prove in-root authority. Outside or unresolved write targets expose only
refusal or cancellation. Before the choices, show the agent's exact change
material on the request with that permission ID. The owner supplies at most
64 KiB of UTF-8 text and discloses the shown and total byte counts when
truncated. For ACP, the owner's preview can also use the last content
update for the matching tool call in the same session and prompt. The diff
path must match the location on the permission request. Explicit content on
the request takes precedence. A request without change material says so and
keeps its offered choices. Change material stays in live events and is excluded from the trail,
Activity and other saved records. Route a child's permission to the parent conversation
and click with its child ID. The host relays an offered answer once. It records
receipt of the request, answer accepted for relay, and resolution separately.
The turn stays waiting until the adapter writer confirms delivery. A drain
that interrupts a pending answer records an unresolved resolution. A late,
foreign, repeated, stale or unsupported answer cannot reach the vendor.
Cancellation and owner loss close the approval path before draining. A
coordinating CLI cannot answer its own or a child's permission request.
A foreign owner's answer is `workbench_permission_stale` regardless of its
claimed IDs. This intentionally withholds whether the permission exists.
A missing or failed relay leaves the action denied or unresolved according to
the adapter evidence. The host sends no fabricated permission response.

For Claude Code, headless stream JSON uses the verified SDK `initialize`
exchange. Use `acceptEdits` for automatic edits and `manual` with
`--permission-prompts host --permission-prompt-tool stdio` for interactive
write approval. Require a successful control reply with the requested effective
mode before sending input. Claude reports `manual` as `default`. Recheck the
mode on the startup event. A malformed or conflicting vendor session ends the
exchange. Require the matching session witness on a resumed turn before
forwarding permissions or accepting a result. Bind `can_use_tool` and replay
acknowledgments to the live request. Treat unexpected and late frames as diagnostics or refusal according
to the active binding. If the owner stops a regular Claude turn after the send
fence and before acknowledgment, revoke its evidence and send one SDK interrupt
on that same stream. A matching success reply establishes cancellation if it
arrives before the terminal result. If the result arrives first, keep that
outcome, show that the interrupt is moot and continue the requested process
drain. A refusal, lost stream or elapsed deadline preserves the uncertain
outcome unless the vendor supplied a terminal result. Confirm native process
drainage separately. A bare print result or EOF is insufficient confirmation
of teardown.

### Agent feedback and retry (decision 81)

The temporary host owns the diagnostics for Claude, Codex, Copilot, Grok and
Antigravity. An attributable protocol failure supplies its error message.
When the protocol closes without a result, the host can use the last bounded
diagnostic from the process pipes. It screens credential values, authorization
links and control characters before exposing text. The turn projection carries
a reason, message and recovery step. A silent process exit includes advice
for reproducing the startup interaction in the intended working folder.
Conclusive failure and uncertain delivery remain separate observations.

Only a matching vendor request and an eligible offered choice enter the
existing permission relay. ACP uses the vendor's tool title, option labels and
opaque IDs when supplied. Codex uses an offered decision and reports the
vendor's reason when present. Claude uses the headless permission-control
exchange. The host enforces the effective edit mode and the bound write
target before offering or forwarding an allow choice. Options that extend
permission beyond the approved request stay unavailable. The vendor owns
any supported choice that persists a setting. Interactive startup trust,
account management and configuration open in the vendor CLI when the turn
protocol cannot carry them.

#### Copilot folder trust steps

Copilot shows "Confirm folder trust" only in its own terminal interface. In
ACP mode it refuses or exits, so Workbench cannot relay the choice and
explains it instead. Workbench does not pass Copilot's `--trust-folder`,
because that activates the folder's hooks, MCP servers and plugin settings;
folder trust stays the user's one-time choice of "Yes, and remember this folder
for future sessions" (user decision, 6 December 2026). Workbench never writes
the Copilot configuration.

For `workbench_copilot_folder_trust_required`,
`workbench_copilot_startup_access_unverified` and a Copilot diagnostic
classified as folder trust, `WorkbenchAgentFailure` carries two optional
fields (coordinator contract decision under decision 81, 6 December 2026):

- `steps`: the ordered steps, each screened by the decision 81 display
  redactor. Open a terminal and run the command; choose "Yes, and remember this
  folder for future sessions", since plain "Yes" lasts only for that session;
  exit Copilot, then Retry or Send again. The unverified case adds a fourth
  step: sign in if Copilot asks, then retry.
- `command`: the display-only command for the first step. Workbench never
  executes it. `copilot_trust::open_command` is its only builder. PowerShell
  uses `Set-Location -LiteralPath '<folder>'; copilot` with a single quote
  doubled. POSIX uses `cd '<folder>' && copilot` with a single quote written as
  `'\''`. The field is absent when the folder is not valid UTF-8, contains a
  control character, contains a PowerShell typographic single quote
  (U+2018 to U+201B), is a relative POSIX path, exceeds 900 characters, or
  would be changed by the display redactor. The first step then names the
  screened folder as a plain instruction.

`recovery` keeps the same steps on one line for readers without `steps`.
`WorkbenchAgentFailure::recovery_lines` is the canonical text rendering: one
numbered line per step, with the command indented on the line after step 1.
The console prints those lines, and the host's refusal output uses them. The
web Workbench renders `steps` as an ordered list, puts the command in a code
block with a Copy button under step 1, and copies the exact command. Without
`steps`, both surfaces show `recovery`. Both fields are skipped when empty,
so earlier projections decode unchanged.

`WorkbenchAgentFailure` is a live turn projection only. The trail's
`AgentDecisionStage::Feedback` records the reason and message, not the
recovery, so `steps` and `command` are excluded from persistence and no
`airk-state/1` or trail schema changes. The Rust-emitted cases
`fixtures/split/i2/workbench_lifecycle/copilot_trust_feedback.json`
(`AIRK_WRITE_COPILOT_TRUST_CASES=1 cargo test -p airkctl --lib copilot_trust_feedback_cases`)
drive both the console test and the web Edge test.

Retry in the browser and /retry in the console prepare a fresh preview.
Only a separately confirmed Send starts a new turn. The browser exposes
Retry after the previous process has settled. After uncertain delivery,
review activity from the earlier turn before confirming again.

Activity recording links the request, selected answer and relay outcome by
the AIRK permission ID. A successful pipe write records delivery to the
vendor's input. Execution needs its own observation. If the choice could
not be delivered, the trail retains the answer and an unresolved
outcome. Feedback that requires action in the vendor CLI records its reason.
Outline capture retains the decision stages and choice IDs. Full text capture
can retain screened text and labels whose locations are safe to disclose.

### Client account and profile

Browser Admin and the Workbench client picker share executable discovery and
roster order. Admin exposes the passive installed rows with their resolved
paths. Account and version observations require the explicit Workbench check. Windows checks the existing
known-folder locations and the Codex standalone installer's fixed current path.

The explicit Windows client picker actions and `airk workbench clients`
invoke two fixed status commands: `claude --safe-mode auth status --json`
and `codex login status`. Each runs in its own atomically assigned Windows
job with closed stdin, capped private output and a three-second deadline.
A picker keeps one observation until the user refreshes it. The one-shot CLI
has no live recording owner and reports child control as unavailable. A bound
owner can expose child control when its native recording route is established.
Host opening,
lease renewal, terminal console startup, preview and Send run no status subprocess.
Send starts the admitted adapter only and may use its startup handshake to
verify sign-in before sending the frozen input.

Grok, Antigravity and Copilot have no documented equivalent standalone
status command in the versions inspected. Show their status as unverified.
For an installed adapter, an unverified status leaves qualified edit modes
available. An unqualified adapter reports its qualification gap. The picker
shows a vendor login command only after an explicit signed-out result.
Sign-in by subscription or API key is accepted. The picker shows the billing
route reported by the status command, or says it is unreported. It discards
raw output, account identifiers and credential values.

The standalone Windows lifecycle fixture uses private temporary folders for
client discovery and account probe working directories. Its debug-only
`test-support` override never falls back to the real Windows Known Folders
or the installed AIRK runtime when the fixture is selected.

Under decision 22, the host uses the CLI's normal profile and the relevant
vendor credential environment when provided. For the selected vendor only, an explicitly set CLAUDE_CONFIG_DIR, CODEX_HOME or COPILOT_HOME must resolve to an absolute protected directory without redirection or parent traversal. An invalid selection refuses status and launch. It does not launch a login
flow, copy or persist credentials, or direct clients to a replacement
profile, account store or endpoint.
[Workbench decisions](../../../../docs/campaigns/workbench-v2/decisions.md)

### Permission levels and preferences

Decisions 53–55 supersede the automatic default. The requested level comes
from the draft, the saved setting for that agent, or the factory Full access
preference, in that order. For an ordinary turn the helper returns the first
supported level at or below the request. A client with no admitted level
cannot receive a prompt. Read-only Help has its own fixed tool policy.
Allow sub-agents remains a separate admission decision.

| Agent | Full access | Auto | Ask before editing |
| --- | --- | --- | --- |
| Claude Code | `--dangerously-skip-permissions` without `--restricted`. The handshake must report `bypassPermissions`. File tools and Bash are available. Native Agent and Task tools stay outside the tool list. | `--permission-mode acceptEdits`, restricted file tools | `--permission-mode manual`, host prompts over stdio |
| Codex | App-server thread `danger-full-access`, turn `dangerFullAccess`, approvals `never`. The equivalent CLI flag is `--dangerously-bypass-approvals-and-sandbox`. | Workspace-write, no network, approval policy `never` | Read-only sandbox, `on-request`, user reviewer and the host's single-edit relay |
| Copilot | `--allow-all` grants tools, paths and URLs. ACP must report Agent mode, model `mai-code-2` and `allow_all=on`. The explicit tool list admits file tools, Bash and PowerShell. | Resolves to Ask. | ACP Agent mode with `allow_all=off`, admitted file tools, explicit human permission reply |
| Grok | Windows Full access after risk acknowledgement. Private ACP sets `session/new._meta.yoloMode=true`. | Refused. ACP cannot verify a restricted mode. | Refused for the same reason. |
| Antigravity | Windows Full access after risk acknowledgement. ACP uses `--dangerously-skip-permissions`. | Refused. Native ACP tools can edit without an approval request. | Refused for the same reason. |
| Gemini | Discovery and skills only. Vendor `--approval-mode=yolo`. | Vendor `--approval-mode=auto_edit`. | Vendor `--approval-mode=default`. No Workbench chat adapter. |

The helper's `review_permission` takes a closed agent ID and optional draft
level. It returns the requested level and source, effective level, saved
choice, global settings revision, warning and acknowledgement status. An
editable review also returns a random 128-bit `action_token` for that agent
and helper instance. A new review replaces the previous token for the agent.
The helper consumes a matching token before forwarding `update_permission`
to the settings owner. Every successful permission write advances the
global settings generation, including a repeated value or clear. Revocation
therefore invalidates outstanding reviews held by other helpers.

Each editable preview freezes the owner settings revision. Every Send,
resume and child start reads current settings before the adapter launches.
A missing acknowledgement refuses Full with
`workbench_full_access_acknowledgement_required`. A changed revision
requires a fresh preview. A child has no independent draft override and
cannot exceed either its parent's level or current saved policy. Only the
separate Allow sub-agents setting admits the Workbench child tools. The
editor composer confirms the fixed risk warning in a trusted host dialog
and rechecks the panel, trust and reviewed selection before recording consent.
The warning reads “Full access lets the agent edit files and run commands without asking.” Clearing a preference restores the factory choice. Revoking
acknowledgement fences future Full launches. [Settings storage](../../../airk-core/src/agent_assist/CONTRACT.md)

The terminal's Read only choice belongs to the conversation and has no stored
level. `/mode` shows it as the current choice, apart from the saved preference.
`/mode save` refuses it and writes nothing. Changing, clearing, acknowledging or
revoking a saved setting and choosing another agent leave Read only on. An agent
that cannot enforce it gets no preview until the person chooses again.

Another agent that the person chooses with `/client` gets its own saved
permission, as in the browser and VS Code. If the permission is then different
or unavailable, the terminal says so after the preview. If it cannot be read,
the earlier agent and its permission stay.

A window that replaces the terminal's conversation, after a reconnect or a
return from index setup, keeps the person's permission choice and reviews it
against the fresh policy. If that policy or agent offers only a stricter level,
the terminal uses it and names the change before the next preview. It never
widens the choice. The earlier preview, Send confirmation and permission answers
are dropped, and the Full access acknowledgement comes from the fresh policy.

Back from index setup also keeps the draft with its evidence. If the original
scope no longer matches, the terminal refuses the return, shows the kept draft
and waits: the person checks again, or types `discard` and the terminal closes.

### Private AIRK tools during project turns (decision 78)

Each project turn prepares its own evidence connection before launching the
selected CLI. The native service retains the exact recording registration,
window or browser selection, catalog revision and startup publication vector.
It rechecks the retained selection and publications around each canonical
read. An expired registration, changed publication or failed recording refuses
the call before evidence is delivered. Tool arguments cannot switch projects,
set a workspace default or select an open scope.

The vendor receives a turn-local stdio server and an endpoint locator. The
locator carries no W4 lease, service credential or catalog selectors. The
host attests the native pipe or socket peer against the vendor's live process
containment before reading and again before returning a result. A permitted
sub-agent has its own containment proof and uses the parent's service
registration and publication fence. Stop fences evidence release before the
process drains. The still-attested connection can submit audit-only refusals
during drain. The endpoint and recording registration close at settlement.
An endpoint also closes when its verified recording generation disconnects.
A copied locator fails at transport after either closure. Such attempts return
no data and create no trail row.

Claude runs with `--safe-mode`, which keeps only in-process `sdk` MCP
servers and drops every stdio server. Claude therefore receives the turn
server as an `sdk` entry in its strict MCP configuration. The host answers
its `mcp_message` control requests on the same stdio pipe to the exact
child, in arrival order, through the same turn recording relay. The control
frame arrives parsed, so the argument digest covers the re-serialized
parameters rather than Claude's original bytes. The host
refuses the turn when Claude's init frame does not report that server
connected. Tool calls reach the relay only from that child's own stdout,
after its init has bound the vendor session and reported the server
connected, and while the turn is not draining. An earlier call returns a
JSON-RPC error with no data and is not sent to the service. Claude's
coordinator `airk-child` server is a stdio server and is dropped the same way.
For 1.9 a Claude turn that asks for children is refused with
`workbench_claude_children_unavailable`, and the picker does not offer
children for Claude ([known issue](../../../../docs/history/campaigns/arbiter/knownissues.md),
[1.9.x design](../../../../docs/campaigns/workbench-v2/claude-subagent-connections.md)). Codex
gets a per-process replacement of the MCP server table. Copilot gets an ACP
stdio descriptor and explicit AIRK tool names in its launch allowlist. Grok
and Antigravity use the same ACP stdio descriptor when their route can start.
The checked launch settings and standalone Help-only tool policy still
apply. The Help SDK uses the same recording admission for its one release
Help tool. The host changes no user MCP configuration file.

The native service commits a structured MCP witness before returning a tool
result. The witness records the tool name, typed outcome, domain-separated argument
and result digests, scope identity, catalog revision, pinned publications
and admitted citation locators. Unknown tools and malformed requests are
witnessed as refusals. An in-flight read that crosses the Stop fence before
release receives a revoked refusal. Recorded metadata survives reload. Use the recording ID
displayed with the console turn to reopen an exact trail. With a file or
subtree grant, the exact trail discloses the MCP witnesses committed under
that same grant and verifies each citation against the granted paths.
Activity settings and retained evidence disclosure still apply.

### Codex app-server

The host launches `codex app-server --listen stdio://` in the existing guarded
Windows job with a bounded NDJSON reader and writer. It negotiates
`initialize` and `initialized`, checks the configured OpenAI account using `account/read`
without requesting a token refresh, and starts a fresh ephemeral thread. It
confirms the returned provider, cwd, approval reviewer, and sandbox policy
before fencing `turn/start`. The input carries the same ordered prompt and
exact frozen attachment text used by Claude. Thread and turn IDs bind
streaming, recording, cancellation, and the terminal witness to the live job.
Resume remains unavailable for this adapter.

Automatic requests the workspace-write sandbox with network access disabled
and approval policy `never`. Ask before editing requests the read-only sandbox
with `on-request` approval and the user as reviewer. Read-only requests the
read-only sandbox with approval policy `never`. These are vendor policy
observations. The picker makes no Windows write-root enforcement claim.
The restricted environment passes through the Windows system drive and
shared-data folder names so vendor startup can resolve its native cache
paths in read-only mode.

In Ask mode, a file approval must match the active thread, turn and proposed
item. The host offers Allow once for an in-root file change without a move
destination or a root grant. When a matching item changes several files,
an edit or deletion requires an existing file inside the intended write
folder. A creation requires an absent target whose nearest existing parent
resolves inside that folder. A failed check names the target and leaves Deny
as the only choice.
The live review lists the files and labels each patch with its path, with
one 64 KiB text limit for the item and exact byte counts if truncated. The
file list and patches stay out of saved records. The host rechecks every
target when answering and relays the original numeric or string RPC ID
once for the whole item. Command approvals expose Deny. On Stop, the host closes the
approval path, sends `turn/interrupt` when the turn ID is known, and waits up
to one second for the matching completion before draining the exact job.
An interrupt acknowledgment alone supplies no terminal witness.

The host bounds the initial handshake at 35 seconds. A known state-store
import wait, followed by startup exit or the deadline, refuses before any turn
input with `workbench_codex_import_timeout`. Fresh status reads return the typed
refusal. Cursor replay retains the terminal snapshot and a plain-language
message. Vendor diagnostics and local profile paths stay off the wire.
[Codex app-server](https://learn.chatgpt.com/docs/app-server) ·
[Phase 0 probe matrix](../../../../docs/campaigns/workbench-v2/phase0/client-matrix.md)

### ACP clients

During Copilot startup, an explicit ACP folder-trust diagnostic produces
`workbench_copilot_folder_trust_required`. A bare ACP authentication refusal
from the configured Workbench profile produces the neutral
`workbench_copilot_startup_access_unverified` reason. Both messages name the
working folder. The explicit trust refusal asks the user to run copilot there
once and choose to trust it. The neutral refusal also asks them to check that
Copilot is signed in.
Unexplained process exits and general diagnostic relay follow decision 81.
Workbench leaves the trust decision with the user and Copilot.

The Windows host uses a private JSON-RPC 2.0 stream inside the same guarded
job. Negotiate ACP version 1, open a fresh session at the approved working
directory with the admitted per-turn MCP descriptor, and send the approved
prompt and frozen attachment as ordered text blocks. Keep the exact attachment text. ACP
filesystem and terminal delegation are disabled on the host side. Check
model and edit mode before dispatch. A new mode needs both the method reply
and an attributable effective-mode observation. Refuse resume until the
adapter verifies its vendor session and history binding.

Copilot uses MAI Code 2, the normal user profile and a fixed tool allowlist.
On Windows its launch environment also admits `PATHEXT`, and no other
adapter receives it. Copilot can take its signed-in account from the GitHub
CLI (`gh auth token`) and finds `gh.exe` only through `PATHEXT`. Without it,
a user who signed in through the GitHub CLI gets ACP -32000 "Authentication
required" from `session/new`. Workbench sends no ACP `authenticate` request.
Read-only admits `view`, `grep` and `glob`. Ask before editing adds
`apply_patch` for both edits and file creation. MAI Code 2 uses `apply_patch`
on Copilot CLI 1.0.123. An Ask turn requires Agent mode and manual
permissions. Workbench relays a once choice only for an edit request that
names one file in the admitted write folder. Full access adds `bash` and
`powershell` and sets `allow_all=on`. An Auto request resolves to Ask.

When Workbench starts the Copilot ACP child, it sets
`COPILOT_CLI_DISABLE_WEBSOCKET_RESPONSES=true` in that child's environment.
This forces HTTP for Copilot inference and works around an upstream ACP
WebSocket 400. With the same Copilot 1.0.123 read-only arguments and explicit
`mai-code-2`, the default transport returned 400 (request
`b69a5789-52b6-461b-ba72-eafa9c7f9a72`) and HTTP returned a model reply (request
`ea1703ce-489c-4aa1-a809-57b90a73dce4`). The override is scoped to the spawned
Copilot ACP process. Remove it after GitHub resolves the upstream failure and
the installed Workbench Copilot 6A cases pass with the override unset.

The Grok and Antigravity ACP adapters resolve the user's installed executable
and pass the normal Windows profile environment through the bounded launch
allowlist. They supply no alternate vendor home, account key or endpoint,
and never start authentication. Grok starts private stdio with leader sharing
and automatic updates disabled. Antigravity starts its ACP session worker
inside the same native job. Full access requests each vendor's native bypass.
The job covers local process lifetime. File writes and terminal commands can
reach beyond the intended folder. The AIRK tool grant stays scoped to the turn.

The [Windows client inventory](../../../../docs/campaigns/workbench-v2/phase0/client-matrix.md#current-workbench-adapter-status)
records the checked versions, offered permission levels and enforcement limits
for Claude Code, Codex, GitHub Copilot CLI, Grok and Antigravity. Grok 1.0.100
returned model and reasoning options without an effective ACP permission
mode. Antigravity 1.5.21 allowed a Default-mode file edit without an approval
request. Decision 80 admits only fresh Windows Full access turns for both,
using the existing risk acknowledgement at Send. Read-only, Auto and Ask
refuse before launch. Workbench-managed child commands and child limits are
unavailable for these adapters. Grok starts with `--no-subagents`.
Antigravity's own native actions and descendants remain under the vendor's
Full access policy.
Vendor resume is withheld until the approved history and vendor identity can
be verified. No mode is substituted for a refused mode. Release qualification
requires each client to complete a live Stop and the private AIRK listing,
read and revocation journey. The Windows inventory records observed results.

The ACP startup deadline begins at Send admission. Grok and Copilot have
15 seconds, and Antigravity has 45 seconds. The console and web show
Starting Antigravity... while it opens the session. A startup timeout drains
the process and says the message was never sent. Antigravity retains
workbench_antigravity_startup_timeout and its suggested CLI check.

After startup, the submitted prompt waits with delivery unconfirmed while
the connection is healthy. Nonempty same-session answer or thought text,
a same-session tool notification with a valid tool call ID, or an accepted
approval request acknowledges the prompt. Thought text is discarded.
Completion requires the correlated session/prompt reply with stopReason
end_turn. Stop and owner loss can end an unconfirmed turn immediately.
A closed stream or an exited process ends the turn after the bounded
diagnostic drain if there is no final reply.

A correlated ACP authentication-required response from initialization or
session creation ends the attempted transport before prompt submission. The
owner view receives a fixed sign-in instruction for that client. Grok uses
`grok login` and Antigravity uses `agy acp --login`, both run by the person in
a terminal. This transport does not forward the provider's error details or
start a login.

Process only output and permission messages for the confirmed session.
Keep the vendor request ID and exact offered option IDs in host memory.
For an in-root edit, a matching human answer may choose the offered
allow-once option. Denial uses the offered reject-once option or the ACP
cancelled outcome. Read-only, unidentified or foreign-session requests
gain no write authority. Keep the user's answer pending until the
original adapter writer confirms delivery. Copilot's permission request can carry
an exact patch in `toolCall.rawInput.diff`; show it when `fileName` matches the
request's one location. Use the existing live review byte budget and keep the patch
out of recording. Duplicate ACP request IDs and
ambiguous one-time options fail the relay. Close the exact job on Stop.

## Private data boundary

Prompts, frozen packet bytes, streamed output text and permission decisions
never enter the public trail, `trail_query`, `/mcp` or unredacted logs.
Owner-authorized delivery and private recording follow their own policies.
The public projection takes only allowlisted metadata. Keep raw vendor
messages, sensitive fields in errors, command input and permission answers
out of ordinary logs, including rejection, timeout and teardown paths.

## Page lease and process lifetime

For browser Workbench open, the CLI obtains its one-use entry proof through
Bearer admission on the verified loopback listener. The browser exchanges it at
`/admin/enter` and lands on the project compose route. Agent helper ownership
continues on the retained private service connection where the native helper is supported.

The bridge proves its live same-human native peer and launcher before it can
bind the host. For a browser, 1E uses the existing Admin session and
anti-forgery checks and the platform peer observer. It binds a separate
per-page authenticated session to the exact host owner generation at launch.
Use single-use, bounded bootstrap material delivered to the launched
top-level page in a bootstrap response or POST exchange. The material never
appears in a URL query string, fragment, browser history or Referer. An
Admin cookie by itself cannot redeem a page session.
Subsequent requests prove the page-specific credential issued at that
exchange. Keep it only in that document's memory. Do not put it in shared
cookie state, storage that a new tab can copy, logs, or the host I2 frames.
Binding consumes the bootstrap once. A second tab, navigation or reload
cannot take over the live owner. Logout or replacement revokes its authority.
Fail closed when the peer or per-page proof is unavailable.

The VS Code launcher binds the live panel generation to the authenticated
native channel. On Windows both standard streams must be pipes with the same
live server process. The host matches that peer to the retained launcher
handle and checks the user SID on that handle. Use the existing W1
window-session owner for service scope
and its lifecycle where applicable. Retain only the verified association to
the Workbench owner in the bridge. A W1 lease is not itself permission to
run a CLI. The host captures the native launcher observer and allocates the
page or panel owner. Renewal carries proof of the original bound generation.
[Window session](../../../../docs/split/contracts.md#25-window-plane-session-identity-and-scope-grants-c3),
[Admin peer and session proof](../../../airk-https/src/admin_plane/CONTRACT.md)

The terminal launcher uses the same private native channel and
negotiates `terminal_console` in protocol 1. On Windows, the terminal host
inherits the launcher's live console and checks that the verified pipe peer
and the host both belong to that console in the same interactive Windows
session before binding the owner. Loss of that proof closes the owner.
On Linux and macOS, stdin and stdout must be inherited ends of the private
duplex socket with the live direct parent running the same AIRK executable.
Terminal binding also requires the foreground terminal group.
The terminal client checks live terminal input and keeps human
confirmation separate from draft and preview input. Terminal claims
use the same W4 scope and owner-generation checks as panel claims.
[Owner frames](../contract/CONTRACT.md#owner-frames)

The physical Window owner renews W2 on a separate I1 connection while a
Tool call, subscription poll, recording request or host frame is outstanding.
The editor session owns that timer for its panel. The terminal and its live
chat own theirs. The Case command holds the same timer through its witness.
Owner-stdio binds the host channel. The evidence-mcp leaf receives an opaque
locator and uses its generation-bound recording relay. Both depend on the
physical owner for W2.

The terminal also sends the host's eight-second `RenewOwner` on its bound
host channel from a separate timer. The editor sends that frame while its
panel is live. If another Workbench request holds the foreground broker, the
renewal uses the existing host's reply router and checks the original epoch
and generation. Closing the owner invalidates this route. A renewal cannot
create a host, restore a closed owner or transfer a grant.
[Decision 89](../../../../docs/campaigns/workbench-v2/combined-read-rework.md)

An OS process guard handles abrupt launcher exit,
and a monotonic lease covers tab closure while the browser stays alive. Renew
on the bound channel only, with a 30-second ceiling measured from the last
accepted renewal. Closing the view, EOF of the owner channel, owner-process
exit or expiry invalidates authority and starts cleanup. Loss of a read
subscriber alone leaves the live owner intact. A different page or replacement
launcher establishes a new owner and cannot inherit pending authorizations.

Contain each turn before releasing CLI execution. Use the existing Windows
`ChildJob` anonymous job, kill-on-close and atomic guarded spawn with explicit
stdio handles. The guarded runner enters that job before releasing the CLI and
all permitted descendants. The helper never inherits the job handle or opts
out of containment. Linux and macOS use private groups and surviving reapers.
[Native child job guarantees](../../../airk-process/src/child_job/CONTRACT.md)
No service API or workbench command accepts an arbitrary PID, process name
or existing job for adoption or kill. The lease and job authority remain
live handles in the owner, separate from observable IDs.
[Windows job](../../../airk-process/src/child_job.rs),
[Guarded spawn](../../../airk-process/src/child_job_named.rs),
[Owner observer](../../../airk-process/src/client_owner.rs)

On whole-turn Stop or owner loss, close admission and pending approvals
first, cancel the adapter where supported, then use bounded drain with the
same native handles. Human Stop with a child ID revokes just that child's
pending approvals and drains its separate tree. The parent and its other
children continue. Whole-turn Stop still overrides all child controls.
Keep controls idempotent and block sends by the closing owner or on the
settling turn. A blocked reader or bounded event queue cannot hold the owner
or its native drain lock. Overflow retains an explicit gap.
`stopped` needs proof of native job or process-group drain or proof that
launch never started. Unavailable
observation or deadline expiry yields `stop_unconfirmed` (**Stop unconfirmed**).
Retain the job owner and capacity during uncertain cleanup and publish later
confirmation if observed. Windows kill-on-close covers abrupt death of the
sole owning host, but a surviving observer still needs proof before reporting
`stopped`. Leave sibling page or panel owners and their jobs alone.

## Children

**Allow sub-agents** starts off for each conversation. Phase 1C refuses an
enabled request until the Phase 2 coordinator and settings owners are wired.
When enabled, admit at
most four child starts in the live parent turn by default. A higher setting is
captured from the verified service instance's owner-only I1
`ControlMethod::AgentSettings { section: "" }` read. The settings owner
supplies `workbench.childLimit` and `workbench.childLimitCautionAcceptedFor`
from the same global revision. A value above four requires confirmation for
that exact value. Change of the setting does not change a live turn. Missing
or invalid settings refuse enabled child admission. The agent CLI and frozen
packet cannot supply either setting. [Settings owner](../../../airk-core/src/agent_assist/CONTRACT.md)

Reserve from that limit before launch so racing starts cannot
exceed it. Terminal children and ambiguous launches count against that turn's
allowance. Duplicate child-start and message IDs with identical bindings
return the existing observation. Changed child payload or message text refuses
without launching or dispatching again. Bind each child to the exact parent click and process
owner. The Windows process limit bounds native resource use separately from
the logical child count. Qualification must prove the adapter cannot bypass the
logical route, including via vendor teams, workflows or subprocess tools.

The coordinating CLI can use `airk workbench agent start|send|read|wait|stop|list`
only over an owner-verified native endpoint for its live turn. Authenticate
both the same human and the exact OS-observed peer's membership in the
exclusive coordinating process domain before any command. On Windows reserve
a private coordinator job within the turn's containment, pin the peer process
identity from the native endpoint, and verify its membership using the native
job handle. A separate child containment is a sibling of that coordinator
job. Neither the command channel nor bootstrap credentials are inheritable
by a child CLI. Give each launch an explicit handle list and remove coordinator
locator and authority material from its environment. A copied locator,
claimed PID or same-user SID alone cannot grant coordinator access. On hosts
that cannot prove the exclusive process domain, child commands remain
unavailable. Whole-turn containment still owns each subordinate tree.

A child inherits the parent's scope, intended write folder and human approval
authority. Before
Send, the host exposes the permitted child adapter destinations. A child may
use only a disclosed and authorized destination. Its
adapter and vendor identities remain distinct. Children cannot create new
delegation authority. AIRK performs no autonomous planning, scheduling or
retry. Human Stop overrides the coordinator, including child work. Normal
completion accounts for active children before releasing the process owner.
There are no descendants between turns, even when the software cannot observe
a child's exact vendor result. If the adapter cannot enforce off or separate
children safely, it cannot advertise the corresponding mode.

#### Native coordinator admission snapshot

A host requests a child policy only when an owner-approved Send enables
sub-agents and the adapter can enforce the restricted coordinator route.
The authenticated recording registration takes a global settings
snapshot through its retained parent binding, before enabling child
admission. The reply carries the settings revision, initial count zero,
the configured limit and its exact caution acceptance. The service
retains the snapshot with that registration for matching readback.
The read rechecks private-file access even if its metadata stamp is
unchanged. Ordinary turns omit the request and reply fields. A missing
or invalid policy closes the provisional registration and refuses
enabled admission. Missing caution acceptance retains its typed
refusal. The coordinator frame has no field for this policy, root or
read scope.

#### Restricted coordinator route (security review)

When a native owner admits an enabled Workbench turn, the host gives the
coordinator one private stdio MCP server for the lifetime of that turn. The
vendor starts the native AIRK executable with the hidden
`workbench child-mcp` command inside the exclusive coordinator leaf. The
server offers exactly `start`, `send`, `read`, `wait`, `stop` and
`list`, using the closed `workbench-agent/1` schemas and the same bounded
host dispatcher as `airk workbench agent`. Tools take typed child data.
There is no shell, executable selector, argument vector, approval tool
or workspace root field. The shared AIRK MCP tool count stays unchanged.

The native pipe binds before vendor launch. The locator names the pipe
and its retained host process. The locator alone grants no authority.
On Linux, an older kernel without SO_PEERPIDFD can admit the inherited
owner channel under independently verified direct-parent custody. The
socket peer must match getppid before and after pidfd_open. The private
stdio descriptors must identify the same live parent, with the launcher
image and foreground group checked against the retained pidfd. A missing
pidfd produces `workbench_owner_peer_proof_unavailable`. The host refuses
separately accepted peer connections. Workbench agents require Linux 6.5
or newer with SO_PEERPIDFD. When the kernel cannot attest the recorder
connection, Workbench reports `recording_peer_proof_unavailable` before
launching an agent. The draft and read surfaces remain available. The
per-turn evidence connection requires the authenticated recording binding
even when durable activity recording is disabled. On Linux, the private children client
checks the socket-bound host pidfd, the host executable and live ancestry.
The host independently checks the caller's exact coordinator group.

Both the initial handshake and each call require an OS-attested
same-account process in the exact coordinator leaf. The host verifies
membership before reading a request and again before dispatch. Child
vendors run in sibling leaves and receive no locator. A copied locator
cannot grant a child or an outside same-account process access.
On Windows and macOS the client checks the host PID and native creation
value against the connected host.

Claude Code uses the strict per-launch MCP configuration and six exact
allowed tool names. Copilot uses its additional MCP configuration for
the current session, a fresh private profile and the explicit
available-tools and allow-tool filters. The helper adds no workspace
trust and keeps the additional configuration out of shared or user
profiles. Neither profile includes shell or vendor sub-agent tools.
The approved effective vendor mode still applies. These are the
adapter settings to qualify on the installed vendor versions. Verify that
both vendors accept the canonical Windows verbatim path (`\\?\...`)
in the stdio server's `command` field.
[Claude CLI](https://code.claude.com/docs/en/cli-reference) ·
[Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) ·
[Copilot permissions](https://docs.github.com/en/copilot/how-tos/copilot-cli/use-copilot-cli/allowing-tools)

Child execution stays in the admitted folder, read scope and edit mode.
The host freezes the coordinator prompt as a new child packet without
inheriting any undeclared attachment or history. Start currently admits
the parent-confirmed vendor destination. An alternate destination needs
an owner-confirmed binding before the host can dispatch to it. Each
child gets its own vendor session, process-owner identity and recording
binding under the parent. A failed recording cannot retry a vendor
operation.

A successful child prompt may leave that CLI idle for an explicit,
one-use Send during the parent turn. Its bounded read observations include
child state and output. Permission offers and answers remain on the
human owner channel. A child offer names the child in the parent's event
stream and consumes one exact decision. Coordinator completion keeps
the vendor alive while admitted children are working or need a person.
It then drains every idle child and the outer job. Human Stop, owner
loss, owner scope change or coordinator loss close the coordinator pipe
and stop the entire tree. The host requests outer job and coordinator
leaf termination before waiting for child drain confirmation. It reports
Stop complete only after the coordinator and every child have drained.
A completed child can be observed by the owner after its process has
been drained.

### Coordinator observations and dispatch

The coordinator uses the closed `workbench-agent/1` frames in the I2
contract. Start carries an adapter ID, request ID and prompt. The host
constructs the child packet from the verified parent's admitted scope,
destination policy and budget. Refuse extra fields, zero identities,
empty or oversized prompts and invalid observation cursors. Start
reserves its request ID before invoking the adapter. A
matching repeat observes the original child. A changed adapter or packet
under that ID is refused. Send reserves its message ID for the exact
child and unchanged message. A lost adapter acknowledgment retains the
original reservation. Read, Wait and List only observe. Stop first closes
that child's admission and approval path. The owner retains its process
capacity until drain is confirmed.

The host matches the parent receipt, frozen scope and admitted
destination before reserving or starting a child. A retained child
cursor binds the parent owner generation, conversation, click and
process owner plus the child ID. Its monotonic sequence identifies
only that child's observations. A gap is explicit, and observing a child
through the coordinator channel never includes a permission offer or
answer. The human channel retains that authority.

Project a waiting permission as **Needs you**, an acknowledged or
streaming child as **Working**, a completed child as **Done**, a failed
or uncertain child as **Blocked**, and a child with no active work as
**Idle**. A terminal observation alone does not establish process drain.

## Native admission handoff

Adopted in the Workbench wire decision. The framed Send follows a claim
transfer on the authenticated native owner channel.

### Private claim schema

The schema ID is `airk.workbench.admission-claim/1`. The suffix
selects version 1. The native transfer contains exactly these fields. Refuse unknown fields and unsupported versions.

| Field | Meaning |
| --- | --- |
| `schema` | The literal `airk.workbench.admission-claim/1`. |
| `claim_id` | A fresh canonical Incarnation used as a private, one-use locator. The transport authenticates the claimant independently. |
| `conversation_id`, `click_id` | The canonical Incarnations of the human-confirmed conversation and click. |
| `owner_generation` | The exact Workbench generation identified by the host's `hello.owner_id`, as a canonical Incarnation. |
| `packet` | The complete frozen 1B `TurnRequest` (`airk.workbench.turn-request/1`) from the approved preview. |
| `captured_scope`, `current_scope` | Complete 1A `SelectedScopeObservation` values. The native scope owner takes the first at preview capture and samples the second when consuming the claim. The observations must match, and both nested `selection.scope_identity` digests must equal `packet.read_scope_id`. |
| `qualified_origins` | The unique 1A `QualifiedOrigin` values for the included items, in first attachment appearance order. Use an empty list for an empty attachment. |
| `binding` | An object with exactly `adapter_id`, `adapter_version`, `executable`, `destination`, `working_directory`, `intended_write_folder`, `history`, `turn_kind` and `effective_edit_mode`. Paths are resolved absolute paths. The intended write folder is required and has a JSON null value for read-only turns. History, turn kind and edit mode use the lifecycle shapes. |

W1 window leases and W4 selection leases are never part of the claim, even
inside nested values. The respective scope owner keeps those leases and the
selection grant. The native process identity remains on the transport.
The claim carries neither a process credential nor its transfer deadline.

### Handoff and consumption

- **VS Code via I2 (`workbench_admission_claim`).** The scope-owning native
  launcher uses the private framed stdio channel to its separate
  `airk workbench owner-stdio` process. Both pipes must identify the same live
  retained launcher under the host's user SID. This operation is outside
  the public `SessionMethod` envelope. The VSIX requests confirmation and
  receives status through its ordinary I2 channel.
- **Browser via I3 (`workbench.admission.claim`).** The user starts
  `airk workbench owner-stdio` in a catalog project or supplies its ID with
  `--project`. The helper opens and keeps the same-account I1 connection.
  The service registers one live helper per project. Its private browser
  Hello reports the host's exact generation and zero lease milliseconds.
  The retained connection owns liveness. EOF closes the host and drains
  its agent tree. The helper opens the project's ordinary Workbench URL.
  The service uses the matching connection for `PrepareTurn`, then
  `Prepared` and `Send` on confirmation under the current Admin selection
  fence. The host admits Admin scope on that branch and Window scope on
  the existing editor branch. Only the editor can use `Transfer` and
  `RenewOwner`. The page gets a preview receipt, binding display and click
  ID, plus the exact frozen attachment text for a ready preview under
  decision 56. Confirmation returns status, and the complete packet and claim stay
  on the native connection. [Local browser trust](../../../../docs/campaigns/workbench-v2/local-trust.md)

  After native registration the verified helper opens a separate private
  recording connection for its generation. The host stages the held
  packet and the service authorizes it against the retained Admin scope.
  The host registers the single-use challenge before releasing vendor
  input. An unverified helper or revoked grant refuses recording while
  ordinary Send retains its current admission rules. The browser helper
  never advertises child admission and refuses a Send requesting
  sub-agents. [Private recording](../../../airk-service/src/workbench_records/BINDING_CONTRACT.md#private-host-to-service-handoff)

The I2 issuer retains its transfer ledger across host replacement. While
the W4 selection is fenced, sample the current observation and require both
observations to match and identify a Window selection owner. Refuse repeated
claim IDs, even for different clicks, and repeated conversation/click pairs
before reserving either. Reserve the claim ID and click before writing the
claim. A failed write leaves the transfer spent. This owner uses the earlier of
the remaining owner or scope lifetime and five seconds for its private
transfer deadline. The deadline is a same-boot native monotonic clock value in milliseconds. It stays outside the claim object. Serialize scope
replacement and transfer under the same native owner lock.

The authenticated I2 control has two request bodies under
`workbench_admission_claim`.

| Body | Meaning |
| --- | --- |
| `{transfer:{claim,expires_at_ms}}` | Hold one approved claim for the live `hello.owner_id`. Reply `workbench_admission_held` with no claim content. Reject invalid or elapsed deadlines. Renewal cannot extend them. |
| `{scope_changed:{owner_generation,conversation_id}}` | Revoke every unconsumed claim for that conversation. Send this before a subsequent transfer or Send once the source scope changes. Reply `workbench_admission_revoked`. |

The broker measures the five-second claim lifetime conservatively from dispatch of the claim request. Its final publication observation reserves at least one second for relay. A deadline produces unobserved source warnings on the frozen packet. The broker preserves confirmed scope refusals and checks the current owner again before relay. The owner independently enforces its expiry. It retains up to `MAX_CLICKS` expired-click records, evicting the earliest claim deadline first. Returning `workbench_send_claim_expired` consumes that record. A repeated Send for the same click receives the ordinary missing-claim refusal. A scope change clears that conversation’s records and closing the owner clears all records.

The single host actor checks liveness and consumes the held payload on the
first eligible Send for its conversation and click, even if the packet then
fails verification. Transfer and click tombstones remain through owner close.
The host discards unconsumed payloads on expiry, scope replacement, view
closure or owner loss. `Host::prepare` compares the full submitted binding and
checks the 1B packet against the native evidence. The receipt pins the scope
digest, packet ID and attachment SHA-256. A matching duplicate Send reads the
existing receipt from the live host.

A consumed claim stays unusable even if the host dies before issuing a
receipt. Version 1 has no replacement-host transfer or recovery receipt.
Report the prior outcome as unknown when there is no receipt. A public click
ID never authorizes another transfer. Any new dispatch requires a new human
click and confirmation. Reject claims from an earlier issuer or host
incarnation after restart.

| Refusal | Condition |
| --- | --- |
| `workbench_owner_unverified` | The native peer, view generation or owner binding fails. |
| `workbench_owner_expired` | The bound owner lease expires. |
| `workbench_packet_binding_mismatch` | The claim is absent, consumed or revoked, or the schema, click, scope, packet or qualified evidence differs. |
| `workbench_send_claim_expired` | The held claim for this conversation and click expired before dispatch. A new preview and human confirmation are required. |
| `workbench_route_unavailable` | The verified adapter, destination or executable binding is unavailable. |
| `workbench_click_conflict` | A repeated click changes its frozen binding. |

These refusals are non-retryable. The [admission vectors](../../../../fixtures/split/i2/workbench_lifecycle/native-admission-claim.json)
pin the common payload and both transport projections. The browser native
leg remains with the 1E owner.

## Standalone feedback

The foreground `airk feedback` command owns its interactive review state.
It freezes one title and Markdown body, the public-visibility notice and the
release tracker. Before delivery, it requires live, separate confirmation
against that review and approval of any displayed redactions. Terminal input
supplies the confirmation. Redirection and session invocation refuse.

The terminal composer's `/feedback` command runs the same foreground flow.
Chat keeps its draft and reviewed turn. While the form owns the console, the
live chat renews the terminal owner and selected scope leases so the active
agent can continue. Chat resumes reading events from its prior cursor when
the form closes.

The native feedback module resolves GitHub CLI after confirmation. It uses
the user's normal profile, removes credential and destination overrides,
pins the repository in the argument list, and sends the verified Markdown
over stdin. Missing or invalid release pins refuse before a child starts or a
posting handoff is offered. Receipts contain detached metadata and validated
issue links.

### Duplicate-post protection

The native feedback module owns review preparation, confirmation and delivery. The CLI adapter owns the command streams and their output format.

Standalone feedback, the terminal console, and the VS Code owner share the native
submit lock and the private per-user dispatch record. After validation, the
sign-in check, and a final scan of the exact title and body, the native
module records the review digest before invoking `gh issue create`.
Validation, secret refusals, unavailable GitHub CLI, and failed sign-in checks
create no dispatch record. The record stores only digests and dispatch times.
It retains up to 256 live digests for seven days, prunes expired entries on the
next dispatch, and refuses new delivery if it cannot safely record the attempt.

The digest stays protected whether delivery is uncertain or GitHub confirms
the post. The initiating console or editor may disappear before it displays
a successful receipt. Another attempt with that digest first receives
`feedback_duplicate_risk_unconfirmed`. The foreground form prints the
warning, shows the exact title and body again, and requires a fresh
`duplicate` confirmation. The shared module verifies that confirmation
against the same live digest under the submit lock. Receipt recovery has no
automatic tracker lookup or retry.

### VS Code owner

The private `vscode_panel` frames supply the native form, notice, tracker,
and exact title and Markdown. Prepare replaces the prior review, even when
the new draft fails validation. Submit refuses redacted previews and
consumes the current review ID. A duplicate-risk refusal occurs before
delivery and keeps that review available for confirmation. The next Submit
may carry `duplicate_risk_digest` only for that same warned review. It
consumes the review before delivery. The editor clears confirmation as soon
as it dispatches Submit, closes the form or prepares a new review.

Closing the form clears the editor's review and discards a native review
that has yet to be submitted. During submission, the editor displays the
posting status and pauses composer Preview and Send, even if the form closes.
Native feedback runs its bounded sign-in check and delivery on a separate
thread. The owner continues responding to Stop and draining the turn's job
while delivery runs. Repeated Stop clicks share the outstanding request.

Panel and webview disposal close the Workbench owner and cancel its lease renewal.
The shared I2 session may continue serving the window. Submit has an independent
correlated reply slot, so ordinary Stop and CloseOwner requests reach the host
while delivery is in progress. On CloseOwner or owner-channel loss the host
immediately stops active turns and lets admitted feedback settle within its
command bounds before exiting. While delivery is in flight,
the owner defers lease expiry. Delivery completion restores the regular lease
for a live owner. A reopened panel uses a fresh owner and the same per-user
dispatch record.

## Project helper feedback

A live browser-page helper owns one immutable native feedback review in memory.
The closed `workbench.feedback` project relay offers `form`, `prepare`,
`request_review` and `status`. Each action after form addresses the same
helper generation. A new preparation supersedes the old review, including
when the edited draft fails validation. Reviews expire after five minutes.
Replay, replacement, disconnection and preparation with redactions cannot
release the reviewed text for posting.

Requesting review starts a bounded interactive confirmation in the helper.
The Windows helper requires a visible console it can verify as foreground at
confirmation. It prints the exact filtered title, body, pinned destination,
public notice and a fresh one-use challenge. Typed input in that console
followed by F8 can confirm once. Esc cancels. An unsupported or redirected console refuses
with `feedback_interactive_required`. A qualified confirmation enters the
existing native `feedback::submit` path and its owner-private cross-client dispatch record.
If that record reports a matching prior dispatch, the console prints the native
duplicate warning and the exact review again. A fresh `duplicate` challenge
and F8 authorize the retry for the held digest. Browser and private review
requests accept no duplicate-risk digest. Status returns the detached result.
Only a locally confirmed missing or signed-out GitHub CLI releases the
native copy or prefilled-URL handoff. An uncertain outcome requires checking
the tracker. The resident service never owns a feedback subprocess.

The [semantic cases](../../../../fixtures/split/i3/browser_feedback_cases.json)
contain the native form and exact filtered preview for the browser fixture.

## Qualification

The implementation uses the [semantic cases](../../../../fixtures/split/i2/workbench_lifecycle/README.md)
for state, authorization and refusal inputs. Run the deterministic client in
the actual helper process path. Test two simultaneous owner windows, sudden
owner loss with inherited pipes still present, lost acknowledgment and
reconnect, permission denial, and Stop with active children. Assert the
observations from vendor transport, authority, and native process lifetime
independently. Add missing- or wrong-owner refusals, lease expiry, incomplete
drain and child-cap races. Real browser and extension relays remain 1E
qualification. No native Workbench runtime or live provider is exercised by the
contract fixtures.

## Screen context

Under Decision 41, Workbench Preview accepts a screen-context item only
inside the ordinary TurnDraft. The closed origin binds the result to the
captured selected-scope identity. Before Send, the owner revalidates the
frozen attachment and requires the same live selection identity. Source
items still use the qualified-origin claim roster. A screen read,
attachment edit and preview do not dispatch an agent. The console retains
the last successful /impact, /related, /map or /tests result and adds it to
the same draft with /evidence add screen. The existing evidence list,
trim and remove commands apply to both forms.

### Browser local scoring

The authenticated browser reads the resident service's built-in model, revision, verification, scorer availability and settings through `workbench.scoring_status`. A project link opens those settings in Workbench Search. The CLI and editor change Search reranking and Screen context selection independently on the private owner channel, using the reviewed configuration revision. Both settings default on. The signed payload supplies the model on every installation. The shared Screen-context preview offers up to 10 eligible items and gives the service time to return the scored prefix after a 12-second request. [Decision 74](../../../../docs/campaigns/workbench-v2/decisions.md)

Under decision 62, an explicit read of a turn may return recording_address in the top-level snapshot. It contains the recording index and recording session for that click. The owner requests it from its authenticated recording connection at read time. A missing registration, disabled activity policy, expired scope, or unavailable recorder omits the field. Stored events, vendor messages and the frozen packet carry no recording address. The CLI, I2 and project browser use the same turn read.

### Private parent-process observations (decision 65)

For a user-started turn, successful native process creation supplies the launch witness. Only text that the selected adapter attributes to the acknowledged assistant stream contributes to the output statement. The host reports the OS exit status observed before forced job termination. Each fact uses the original private recording registration. The host collects at most one bounded statement, after the service acknowledges the launch with its admitted capture level. An unavailable recorder or a full queue cannot resend input to the agent. The browser, console and editor use this same host. For a recorded turn, the host reports the process as stopped after the recorder acknowledges the final observations. The browser and editor read the trail again when that state arrives. [Recording admission and disclosure](../../../airk-service/src/workbench_records/BINDING_CONTRACT.md#host-observed-turn-activity-decision-65)

After a successful terminal result, the host closes the agent's input and
gives the process up to one second to exit. While a finished read-only
Copilot process is closing,
the conversation can queue one next Send. Its original claim and receipt
are checked through normal admission after the previous job drains and
its registration closes. Stop for the queued click, owner loss, or scope
change cancels the queued Send before admission. A finished write turn retains its slot through job drain so its
final folder snapshot cannot include the next turn's work. The host confirms
job drain before recording the observed exit. An explicit Stop or owner loss
that interrupts the turn records cancellation. If cleanup forces exit before
an OS status is observed, the record reports an unknown process outcome.
During editor reload the broker gives the original host a bounded opportunity
to drain and flush its receipt before releasing the window session. The editor
restores the Workbench tab with a notice about interrupted work. A fresh
owner opens a new conversation if the person sends another turn.

### Write-folder change witness (decision 88)

The host owns only the timing. For an edit turn it asks the recording
service for the baseline after registration and before the vendor receives
input, waiting at most 3.5 s, and queues `TreeDrained` after the exit fact
once the whole tree has drained. The host never walks or reads the write
folder and never runs `git`. The service owns the snapshots, the diff and
the rows ([binding contract](../../../airk-service/src/workbench_records/BINDING_CONTRACT.md#write-folder-change-witness-decision-88)).
The console, browser and editor show the resulting rows through the one
canonical trail read.

### Foreground terminal colors

The color console samples its terminal before its first paint. On Windows it reads the active background attribute and its actual screen-buffer palette entry. On Unix it queries OSC 11 with an 80 ms deadline and preserves the keyboard input received during the query. If the terminal cannot supply its color, the final background index in `COLORFGBG` selects the theme. The default is dark. Set `AIRK_WORKBENCH_THEME=light` or `dark` to override detection. `NO_COLOR` and `AIRK_WORKBENCH_PLAIN` take precedence and skip the query.

### Owner reply deadline and terminal reconnection

Prepare observes publications before handing its request to the owner relay. The owner has 20 seconds to reply to a context-enabled Prepare and four seconds to reply to an ordinary Prepare. The broker measures both limits from handoff. A late reply stays tied to its original request. On timeout the broker returns the retryable `workbench_owner_busy` and retains the owner session. A broken owner input or output pipe immediately wakes waiting exchanges and starts console recovery. An invalid frame or unmatched reply ID closes that stream with a nonretryable protocol error. The console keeps the draft and waits for an explicit reopen or quit. Only a disconnect qualifies for the disconnect advisory. The console opens the same project through window admission and checks its live grant and destination before restoring local query, selected evidence, draft and input. The console shows the restored draft once window admission and the destination check succeed. It checks the live publication on the next scoped action or lease refresh. The new session requires a fresh preview. A turn interrupted during Send has an unknown outcome. Recovery never repeats a Send, save or permission decision.

The console makes three admission attempts with short backoffs. After exhaustion R starts another group, and Ctrl+C or F10 exits through normal terminal restoration. A renewal on a validated lease may report the closed connection class under decision 70. The service rate-limits that advisory independently of admission.

### Live console Search and recorded activity

The originating Search response binds the returned excerpt, its locator and its recorded revision. The console checks that the window still grants the selected project, indexes and source scope. A later member status timeout marks that member's coverage as “could not verify”. If the native status observation reports `combined_status_timeout` and requires fresh brokerage, the console authenticates a new catalog read through the existing window lease, checks the complete grant and marks each member unverified. The excerpt stays available to open or attach at its recorded revision. Continuations must still belong to the original query and publication. A changed grant, foreign source or substituted locator invalidates the selection.

Recorded activity comes from the accepted outline events for the click-bound session. The console revalidates its window grant and recording address. It presents a cited source's “could not verify” notice alongside the recorded event. The frozen packet summary stays separate from the events.

The console Trail command opens the last recorded turn in its live session.
A reopened console can read an exact retained session under the new W4
grant. The turn status prints the reopen command. Exact Trail reads request
full text through the private owner and show the capture and disclosure
the native records owner returns.

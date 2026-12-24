# Make agent chat usable on first open, and say why when it is not

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Owner decision, 13 December 2026, from the simplification review ([README](README.md#owner-choices-between-this-plan-and-the-simplification-proposal-13-december-2026)):** Choice 4: "Propose Options" and "Use in draft" are removed. The send row holds Preview and Send. #7 drops their repair. Where this overrides the plan below, the decision wins.

## What the user sees

A new user opens the Workbench, in VS Code or in the browser, and wants to talk to an agent. The agent conversation panel is there, but nothing in it works yet, and nothing says why:

- **The agent menu is empty.** VS Code shows one option, "Choose an agent". The browser shows a disabled "Choose a client". Opening the menu does nothing.
- **Preview and Send do not work.** In the browser both buttons are disabled with no reason. In VS Code **Preview outgoing** is enabled, but pressing it fails with "Choose or refresh clients before Preview." or "The native selected-scope observation is unavailable. Search the current scope again before Preview.", and the card that shows it reads "AIRK couldn’t finish preparing a sendable preview. Refresh the current view."
- **The only control that loads agents is hidden.** It is **Choose or refresh clients**, inside the collapsed section "Client, folder and instructions".
- **In the browser that control often cannot help.** Unless the page was opened by `airk workbench --web`, it answers "Agent chat needs a local Workbench session for <project>. Open the project from the local AIRK command line, then check the available clients again." The command is never named.

Around that main problem there are smaller ones: sign-in status that is fetched but not shown, a working folder the user cannot choose in VS Code, a disabled **Allow sub-agents** checkbox that looks broken, different names for the same editing level, a byte count that ignores the context switch, Antigravity shown as "agy", and a terminal Workbench that starts on Claude Code whether or not it is installed.

## Causes

### 1. Agents are loaded only on request

- **VS Code.** `WorkbenchPanel.refreshClients` (`packages/vscode/src/workbench/panel.ts:1002-1019`) is the only loader, and it runs only on the `composer.clients` message (`panel.ts:792`). That message comes from the **Choose or refresh clients** button inside "Client, folder and instructions", or from the "Outgoing preview needs attention" card (`packages/vscode/src/editorWebview/editorShell.tsx:519-524`). Nothing calls it when the panel opens. Until then `renderComposer` fills `#client` with the single option "Choose an agent" (`packages/vscode/src/workbench/webview.ts:66`).
- **Browser.** `helper` starts `undefined` (`packages/admin/src/BrowserComposer.tsx:157`), and only `checkClients` (`BrowserComposer.tsx:268-287`) fills it. That is wired only to the same hidden button (`BrowserComposer.tsx:547-554`). The picker is disabled while `!helper?.clients.length` (`BrowserComposer.tsx:424`). A scope change sets `helper` back to `undefined` (`BrowserComposer.tsx:225`), so the user must find the button again after every scope change.

### 2. Browser chat needs a helper that nothing names

Browser agent turns run through a local helper process, started only by `airk workbench --web` (`crates/airkctl/src/cli/workbench.rs:54-56`, `open` at `workbench.rs:356-383`). `composerApi.capabilities` (`packages/admin/src/composerApi.ts:131-134`) turns the service's `workbench_helper_unavailable` refusal into `null`, and the composer then prints the sentence quoted above (`BrowserComposer.tsx:551`). It never names `airk workbench --web`, or `--project` for a project that is not the current folder. Opening the browser Workbench from Management (`airk open`) never starts a helper, so for that path agent chat cannot work.

The same unnamed helper blocks **Agent profiles** ("Open the project with its Workbench helper running to review skills and permissions.", `packages/admin/src/AgentProfiles.tsx:136`) and **Report a problem** ("Open the local Workbench for this project to review and post an issue.", `packages/admin/src/BrowserFeedback.tsx:23`; "Check the project helper console." at `BrowserFeedback.tsx:137`). Both offer their actions before the helper's availability is known.

When the helper does start, nothing tells the user to keep its terminal open. `serve` in `crates/airkctl/src/workbench/host/browser.rs:110-126` opens the page and then blocks without printing anything. It also takes the current directory as the agent's working folder without saying so.

### 3. Sign-in and availability are fetched but not shown

The service returns a status label for each agent, for example "Not signed in. Run `claude auth login`." VS Code stores it in `ComposerClient.label` and `unavailableReason` (`capability` in `packages/vscode/src/airkctl/workbenchOwner.ts:376-382`). The menu, however, shows only `agentDisplayName(client.id)`, and the details show only "Connection: Client checked" or "Check this client before sending" (`webview.ts:66`). Unavailable agents can be selected like available ones. A refused Send then says to "use its login command in the client list", and that list shows no command.

The browser does disable an unavailable option, but labels it with the name only (`BrowserComposer.tsx:427-428`). The status labels appear only in the collapsed "Installed agent status" list (`BrowserComposer.tsx:548-549`). After a refresh, `checkClients` silently selects the first eligible agent when the previous one became unavailable (`BrowserComposer.tsx:277-278`).

The service checks sign-in only for Claude Code and Codex. `status_arguments` in `crates/airkctl/src/workbench/auth.rs:39-45` returns `None` for the others, so they report nothing.

### 4. Preview and Send give no reason, and VS Code Preview needs a prior search

- **Browser.** Preview is enabled only when `ready` holds (`BrowserComposer.tsx:184`). `ready` combines five conditions: kept history at most 16,384 bytes, a non-empty message under 8,192 bytes, a selected client, a mode that client allows, and a working folder from the list. Send also needs a ready preview, no pending Full access acknowledgement and no turn in flight (`BrowserComposer.tsx:585`). Only the history limit and the message size have a visible message.
- **VS Code.** `#previewOutgoing` is disabled only while feedback is posting (`webview.ts:66`), so it looks ready when it is not. `preparePreview` (`panel.ts:1020-1048`) then refuses in three cases:
  - with no local folder ("Open a local workspace folder before Preview or Send.", `panel.ts:1229`);
  - with no loaded agents (`panel.ts:1027`);
  - when `windowScope.selectedScopeObservation()` is empty (`panel.ts:1029`), which it is until a search has run in this scope. A user who only wants to chat has no reason to search first.
- **The reason is lost.** Each refusal goes to `previewError`, and the card passes it through `workbenchErrorText(…, 'preparing a sendable preview')` (`editorShell.tsx:521`). That function keeps only a leading snake_case code, so the real sentence appears only under **Technical details** (see [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md)).
- **No busy state.** VS Code shows none while the preview is prepared. Each click increments `previewGeneration` and clears the previous preview (`panel.ts:1021-1023`), so a second click silently supersedes the first.
- **The button names differ.** "Preview outgoing" in VS Code (`webview.ts:66`), "Preview outgoing turn" in the browser (`BrowserComposer.tsx:584`).

`previewRecipientProblem` (`editorShell.tsx:35-48`) already explains problems with an existing preview in plain words. It is the right pattern, but it runs only after a preview exists.

### 5. VS Code always uses the first workspace folder

`WorkbenchPanel.workingDirectory` (`panel.ts:1227-1231`) returns the first `file`-scheme workspace folder, and `nativePort` passes that to the owner (`panel.ts:1234`). The composer line reads "Edits go to" or "Intended folder" with a folder name (`editorShell.tsx:499`), but the user has no way to change it. In a multi-root workspace the agent may work in the wrong folder. The browser has a **Working folder** menu (`BrowserComposer.tsx:555-559`). It is hidden inside the same collapsed section, and it defaults to the first project folder (`BrowserComposer.tsx:156`).

### 6. Propose Options and Use in draft behave differently in each host

- **VS Code.** **Propose Options** and **Use in draft** are enabled only when a current preview's receipt includes context (`hasContext` in `webview.ts:66`). Pressing either replaces the whole message with a template (`panel.ts:795-805`), which invalidates the preview, so the buttons disable themselves again. The user's own text is lost. **Use in draft** and **Stop** sit inside a collapsed "More turn actions" (`webview.ts:23`). No reason is shown while the buttons are disabled.
- **Browser.** **Propose Options** is always enabled. It appends "Compare the available options and cite the evidence for each." to the message, even when no context is selected (`BrowserComposer.tsx:583`). The browser has no **Use in draft**.

### 7. The byte count ignores the context switch, and the switch is mislabelled

Before a preview, both hosts show the sum of all retained items as "N source bytes" (`BrowserComposer.tsx:440-441`, `editorShell.tsx:459-460`), whether or not **Send screen context** is ticked. Unticking it sends no evidence at all (`composerApi.ts:151`: `evidence: input.context ? input.evidence : []`), so the count overstates what will be sent.

The label is also wrong. The checkbox controls all selected evidence, but "screen context" elsewhere means evidence captured from a screen ("From this screen"). In browser Help chat the checkbox is disabled but may still show ticked (`BrowserComposer.tsx:544`).

### 8. Allow sub-agents is always disabled

Both composers render `<input type="checkbox" disabled/> Allow sub-agents`, and the only explanation is a hover title (`BrowserComposer.tsx:574`, `editorShell.tsx:500`). VS Code hard-codes `allow_subagents: false` in the turn (`workbenchOwner.ts:227`). The terminal Workbench does support it, with `/subagents on|off` (`crates/airkctl/src/cli/workbench/chat/live.rs:103-104`, setter at `live.rs:1365`). [Workbench decisions](../../../campaigns/workbench-v2/decisions.md) 2 and 16 describe **Allow sub-agents** as a user setting that starts unchecked with a limit of four, so the graphical hosts show a control that the plan promised and the code never delivers. Keyboard and touch users never see the tooltip.

### 9. The same editing level has three names

| Where | Label | Source |
| --- | --- | --- |
| VS Code level menu | "Auto" | `webview.ts:28` |
| VS Code summary line | "Auto" | `editorShell.tsx:312` |
| VS Code access line | "Edit automatically" | `webview.ts:41` |
| Browser menu and summary | "Edit automatically" | `MODE_LABELS` in `BrowserComposer.tsx:32` |
| Agent profiles | "Auto" | `labels` in `AgentProfiles.tsx:19` |

The browser also prints the raw source value ("Source: draft.") at `BrowserComposer.tsx:449`. Agent profiles maps the same values to words (`sources` in `AgentProfiles.tsx:16`).

### 10. The browser always says "Billing: Unknown"

The browser preview prints the fixed text "Billing: Unknown" (`BrowserComposer.tsx:79`), and the Context tab prints "Billing unknown" (`BrowserComposer.tsx:500`). The service sends a billing route with each client. VS Code shows it (`billingMode`, `workbenchOwner.ts:380`; `webview.ts:66`), but the browser's `capability` parser in `composerApi.ts` does not read it.

### 11. Antigravity shows as "agy"

`agentDisplayName` (`packages/ui/src/workbench/roleSurface.ts:9-12`) knows only `claude`, `codex`, `copilot` and `grok`. Every other id is printed raw, so Google Antigravity appears as "agy" in both Workbench pickers. It is one of the hand-written agent lists in [agent-discovery-fix.md](agent-discovery-fix.md).

### 12. A compose bookmark does not reopen a conversation

The route `/admin/spaces/<project>/workbench/compose/<id>` (`packages/admin/src/browserRoutes.ts:14,33`) passes the id to `BrowserComposer` only as the new conversation's id (`BrowserComposer.tsx:146`). History and the turn address start empty, so a bookmarked or reloaded compose page shows an empty conversation with no explanation and no link to the recorded turn.

### 13. The terminal Workbench starts on Claude Code

`live.rs:350` sets the adapter to `"claude"` when `--adapter` is absent, without checking what is installed. A permission-read failure other than an interruption is swallowed into "no permission" (`live.rs:369-372`). A user without Claude Code learns this only when a preview fails with "The selected agent has no verified permission level. Check /mode or choose another client."

### 14. Smaller items

- **Tool activity.** The VS Code tab shows the raw turn phase, for example "terminal" (`editorShell.tsx:495`), instead of `turnState(turn)`, which the rest of the panel uses.
- **Attachment budget.** VS Code lets the user set the attachment budget (4 to 32 KB, `#budget` in `webview.ts:23`). The browser has no such control and always sends `attachment_budget_bytes: null` (`composerApi.ts:150`).
- **Agent profiles link.** VS Code's composer has a link to agent profiles (`composer.manageProfiles`, `panel.ts:791`). The browser composer has none.

## Proposed fix

1. **Load agents when the panel first opens, in both hosts.**
   - VS Code: call `refreshClients()` after the webview's first `ready` message, and again after a scope change.
   - Browser: call `checkClients()` from an effect when the composer first becomes visible, and after `selectedScope` changes.
   - While loading, the picker shows "Checking agents…" and is disabled.
   - Move **Refresh agents** out of "Client, folder and instructions" to sit beside the picker.

2. **One readiness state for the conversation panel, shared by both hosts.** Add a `composerReadiness` function in `packages/ui/src/workbench/composeDraft.ts`. It returns the first unmet condition, with its message and the control or command that fixes it, from this ordered list:

   | Condition | Message |
   | --- | --- |
   | Agents not checked | "Checking agents…" |
   | Browser helper missing | "Agent chat in the browser needs the Workbench helper. Run `airk workbench --web --project <id>` in a terminal and keep it open." with **Copy command** and **Check again** |
   | No agent installed | "No supported agents were found." with a link to Management → Agents |
   | Selected agent unavailable | The service's status label, for example "Not signed in. Run `claude auth login`.", with **Copy command** |
   | No working folder | "Choose a working folder for the agent." (VS Code: "Open a local workspace folder.") |
   | Empty message | "Type a message." |
   | Full access not acknowledged | "Acknowledge the Full access risk." |
   | Preview needed (Send only) | "Preview first." |

   Render the message on one line under the send row, linked to both buttons with `aria-describedby`. Disable **Preview** and **Send** until their conditions are met. Replace `previewRecipientProblem` and the browser's bare `ready` with this function, so both hosts give the same reasons.

3. **Show the helper requirement in place of the composer** when the browser helper is missing. Put the exact project-scoped command in that card, as above. In `airk workbench --web`, print after the page opens: "Workbench is open in your browser for <project>. Keep this terminal open while you use agent chat. Press Ctrl+C to stop. Agent working folder: <path>." That line goes in `serve` in `browser.rs`. Give **Agent profiles** and **Report a problem** the same helper check and card, through one shared helper-readiness component used by `BrowserComposer`, `AgentProfiles` and `BrowserFeedback`.

4. **Remove the prior-search requirement from VS Code Preview.** When `selectedScope()` is empty, `preparePreview` reads the selected scope itself, through the same window-scope read the search uses, before refusing. If that read fails, the readiness line says "Run a search in this project first so AIRK knows which folders the agent may read." with a **Search** button.

5. **Show agent status in the picker.** Each option reads "<name> · <status>", for example "Claude Code · Ready", "Codex · Not signed in" or "Grok · Sign-in not checked". Unavailable agents are disabled. When the previously selected agent becomes unavailable, keep it selected and shown with its reason instead of switching silently. For agents whose sign-in the service cannot check, say "Sign-in not checked" rather than nothing.

6. **Busy states.** While a preview is prepared, the button reads "Preparing preview…" and is disabled, in both hosts. **Stop** stays independent. Use the shared busy pattern from [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md). Use one button name in both hosts: "Preview outgoing turn".

7. **Let VS Code choose the working folder.** Add a **Working folder** menu listing the local workspace folders. Hold the choice in `ComposerState`, pass it to `WorkbenchOwnerClient` instead of `workingDirectory()`'s first folder, and invalidate the preview when it changes. In both hosts, show the menu next to the "Edits go to" line, not inside the collapsed section.

8. **Make Propose Options one behaviour.** Move the suggested text to `packages/ui/src/workbench/composeDraft.ts`. In both hosts the button inserts the suggestion into the message instead of replacing it. It is enabled whenever context items are selected, and its readiness line otherwise says "Add context first". Show **Stop** outside "More turn actions" while a turn runs. Remove **Use in draft**, or add it to the browser too (owner decision below).

9. **Count only what will be sent.** Before preview, the byte line shows "0 bytes will be sent · N bytes kept in the draft" when context is off or Help chat is on, from the same `context` and Help rules that build the draft. Rename the checkbox "Attach selected evidence (N items)", and the "Screen context" row in `Summary()` (`roleSurface.ts:38-46`) to "Evidence".

10. **Allow sub-agents.** Until a graphical host supports it, replace the disabled checkbox with one visible line: "Sub-agents can be allowed in the terminal Workbench (`/subagents on`)." Do not leave a control that cannot be used (owner decision below).

11. **One set of editing-level names.** Export `EDIT_LEVEL_LABELS` and `PERMISSION_SOURCE_LABELS` from `packages/ui/src/workbench/composeDraft.ts`. Use them in `webview.ts`, `editorShell.tsx`, `BrowserComposer.tsx` and `AgentProfiles.tsx`. Pick one name for `automatic` (owner decision below).

12. **Show the billing route in the browser.** Read `billing` in `composerApi`'s `capability` parser and show it where "Billing: Unknown" is now.

13. **Agent names from the shared catalog.** Replace `agentDisplayName` with the catalog in [agent-discovery-fix.md](agent-discovery-fix.md). Until that lands, add `agy` ("Google Antigravity") and `gemini` ("Gemini CLI").

14. **Compose bookmarks.** When the route carries a compose id that this browser has no active turn for, show "This link opens a new conversation. Recorded turns are under Records." with a link to the project's Records view. Do not invent a new address resolution without an owner decision.

15. **Terminal default agent.** When `--adapter` is absent, read the installed-agent inventory and start on the first installed agent with a verified permission level. With none, start in search-only mode and print "No agent is installed or signed in. Search works now; run /clients to see why." Surface the permission-read failure instead of swallowing it.

16. **Small items.**
    - Tool activity shows `turnState(c.turn)`.
    - Add the attachment budget to the browser `ComposerContext`, or remove it from VS Code (owner decision below).
    - Add a **Manage agent profiles** link to the browser composer.

The composer's Context tab and its excerpt editor have their own defects, written up in [context-briefs-conflicts-fix.md](context-briefs-conflicts-fix.md).

## Tests

- **Panel test (VS Code).** After `ready`, `composer.clients` is requested once without a click. The picker lists the fixture's agents with their status labels, and unavailable agents are disabled.
- **DOM test (browser).** Mounting a visible `BrowserComposer` calls `capabilities` once. With a `null` result, the composer shows the helper card containing `airk workbench --web --project <id>`, and Preview and Send are disabled with that reason.
- **Readiness table test.** For each row of the readiness table above, a unit test of `composerReadiness` gives the stated message. The expected strings are written out in the test. Both hosts render the returned message.
- **Panel test (VS Code Preview).** Preview succeeds without a prior search, using the on-demand scope read. A fixture where that read fails gives the "Run a search in this project first" line, not a raw refusal.
- **Working folder test.** In a two-root workspace, choosing the second folder sends that folder's path to the owner, and the preview is invalidated on change.
- **Propose Options test.** In both hosts the button inserts its text and keeps the user's own message.
- **Byte count test.** With context off, both hosts show "0 bytes will be sent".
- **Terminal test.** Without `--adapter`, and with an inventory lacking Claude Code, the console starts on an installed agent, or in search-only mode with the stated message.
- **Owner approval.** A screenshot gallery of the composer in each readiness state, in both hosts, for owner approval before implementation.

## Owner decisions

1. **Allow sub-agents.** Implement the setting in the graphical hosts, as decisions 2 and 16 describe, or remove the checkbox there and point to the terminal for 1.9.1? This plan assumes removal for 1.9.1, with the graphical setting tracked as follow-up work.
2. **The `automatic` level name.** "Auto" or "Edit automatically"?
3. **Use in draft.** Keep it in VS Code and add it to the browser, or remove it?
4. **Attachment budget.** Add the control to the browser, or remove it from VS Code?
5. **Compose bookmark.** Should a compose id resolve to a saved transcript, or only explain that it starts a new conversation?

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| OPUS-001 | Opus | blocker | Browser agent menu disabled; helper requirement shown only after the hidden button, command unnamed |
| OPUS-002 | Opus | major | Neither host loads installed agents when the Workbench opens |
| fable-BWB-01 | Fable | blocker | Browser agent dropdown disabled until hidden "Choose or refresh clients"; command not named |
| fable-VWB-01 | Fable | blocker | VS Code agent dropdown holds only "Choose an agent" |
| AGY-BW-01 | Antigravity | blocker | Browser `helper` never checked on mount; refresh button inside collapsed details |
| AGY-VS-04 | Antigravity | blocker | VS Code never calls `composer.clients` on open; Preview enabled but fails |
| ASTRA-005 | Astra | blocker | Browser first-use picker unusable until a hidden capability check |
| SOL-013 | Sol | blocker | Fresh browser chat has no primary action to set up an agent |
| COP-B04 | Copilot | blocker | Browser chat asks for a terminal helper without the exact command |
| grok-017 | Grok | major | Helper-missing text says "local AIRK command line", not `airk workbench --web` |
| COP-M05 | Copilot | major | Agent profiles and Feedback offer actions before helper availability is known |
| OPUS-045 | Opus | major | `airk workbench --web` prints nothing about keeping the terminal open or the working folder |
| fable-VWB-14 | Fable | major | VS Code hides sign-in status and lets unavailable agents be selected |
| SOL-014 | Sol | major | Browser unavailable agent shows only its name; refresh switches agent silently |
| fable-VWB-03 | Fable | major | VS Code Preview needs folder, agents and a prior search, none stated |
| OPUS-003 | Opus | major | VS Code Preview refuses until a search has run, with internal wording |
| OPUS-012 | Opus | major | Browser Preview and Send disabled with no reason |
| fable-BWB-09 | Fable | minor | Browser Preview/Send give no reason; button names differ between hosts |
| SOL-026 | Sol | major | VS Code Preview has no busy state and can be superseded by repeated clicks |
| grok-039 | Grok | cosmetic | Composer's disable-with-reason messages are the pattern to reuse |
| ASTRA-024 | Astra | major | VS Code agent working folder fixed to the first local folder |
| SOL-025 | Sol | major | VS Code offers no working-folder choice; browser does |
| ASTRA-004 | Astra | major | Propose Options and Use in draft replace the message and invalidate the preview |
| SOL-046 | Sol | major | Propose Options means different things in the two hosts |
| fable-VWB-18 | Fable | minor | Propose Options disabled without reason in VS Code, always enabled in browser |
| OPUS-022 | Opus | minor | Propose Options and Use in draft disabled without reason; Stop hidden |
| ASTRA-006 | Astra | major | Byte count ignores the context toggle and Help chat |
| fable-VWB-16 | Fable | minor | "Send screen context" actually controls all selected evidence |
| AGY-BW-10 | Antigravity | major | Browser Allow sub-agents permanently disabled, tooltip only |
| AGY-VS-12 | Antigravity | major | VS Code Allow sub-agents permanently disabled, tooltip only |
| ASTRA-052 | Astra | minor | Allow sub-agents disabled in both hosts; console supports it |
| fable-VWB-17 | Fable | minor | Allow sub-agents checkbox has no handler, only a tooltip |
| grok-005 | Grok | minor | Always-disabled Allow sub-agents; console `/subagents` works |
| OPUS-011 | Opus | minor | Allow sub-agents disabled; VS Code hard-codes `allow_subagents: false` |
| SOL-032 | Sol | minor | Allow sub-agents looks configurable but is not |
| fable-VWB-25 | Fable | minor | Same editing level called "Auto" and "Edit automatically" |
| OPUS-013 | Opus | minor | Editing level names differ; billing shown differently |
| fable-BWB-08 | Fable | minor | Browser always prints "Billing: Unknown" |
| fable-VWB-24 | Fable | minor | `agentDisplayName` shows Antigravity as "agy" |
| grok-016 | Grok | minor | `agentDisplayName` omits agy and gemini |
| SOL-015 | Sol | major | Compose bookmark id does not reopen the saved transcript |
| AGY-CLI-05 | Antigravity | major | Terminal Workbench hard-codes the Claude adapter |
| SOL-040 | Sol | major | Terminal defaults to Claude and swallows the permission failure |
| OPUS-021 | Opus | cosmetic | VS Code Tool activity shows the raw phase string |
| OPUS-050 | Opus | cosmetic | Attachment budget control only in VS Code; browser sends null |
| grok-050 | Grok | cosmetic | Browser composer has no link to agent profiles |

# Make Evidence desk results usable

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: defect recorded on 13 December 2026 for 1.9.1, and extended the same day from the seven-agent UI audit to cover the browser Evidence desk, the evidence form and changed-file review. No code has changed. The owner approves the fix before work starts.

## What the user sees

In the VS Code Workbench, the owner opened **Evidence desk**, chose **Evidence task: Find passages**, searched munarium for "server" and clicked **Find passages**. The results appeared as a list of cards. Each card has:
- a path as its title, such as "docs/lab/example/lab.py";
- a locator line, such as "munarium · docs/lab/example/lab.py · lines 41–42 · Indexed version 30";
- a readiness line, "Meaning-based search partly ready · Source discovery ready";
- the passage text, such as "class Server:".

A card has no button, link or menu. The user cannot open the file, read more than the snippet, add the passage to the agent's context, pin it to a brief or check its citation. The results are a dead end.

The browser Workbench's **Evidence desk** shows the same cards with the same gap. The audit found four more problems on this screen:

- **The form is disabled or refuses without saying why.** With no folders chosen for the window, every field and button in the VS Code form is greyed out and nothing explains it. With folders chosen, **Show file outline**, **Read indexed lines** and **Check original file** stay enabled while the Folder is "All selected folders", then refuse on submit with "Choose the folder that indexes this file." Their **Indexed file path** must be typed by hand.
- **"Impact and agent facts" can send a browser user to a page where nothing can be changed.** When an evidence tool is turned off, the browser says "This evidence tool is off. Turn it on in Agent settings, then try again." The browser's Agent settings page is read-only. Every other failure reads "AIRK couldn't finish the review. Check the selected folder and try again.", with the actual reason only under **Technical details**.
- **Changed-file review takes different input on each host.** The browser asks for exact paths or a pasted Git unified diff ("Browser Admin cannot observe Git staging or unsaved editor buffers."). VS Code reads Git and, when that read is refused, offers no paste fallback (unconfirmed on an installed host).
- **The VS Code tools button says "Open Management Impact"**, while the same screen's button and the command say "Impact and agent facts" and "Review Changes and Agent Facts".

## Cause

The Evidence desk is drawn by `evidenceDeskComponents` in `packages/vscode/src/editorWebview/evidenceDesk.ts`.

1. **The result card has no actions.** `Results` renders each row as an `article` holding the title, the locator, the readiness line and the text. Its only button is **Retry**, shown on a failed read. The Search page's result card (`SearchResult`, in `packages/ui/src/workbench/roleSurface.ts`) has **Inspect passage** and **+ Add to context**; the Evidence desk does not reuse it.
2. **A row keeps too little to act on.** `projectEvidenceRows` reduces each native hit to an `EvidenceRow` holding display text only: folder name, title, location string, text, version label, readiness and coverage. It drops the index ID, the path and line numbers as numbers, the publication revision and the content hash. Opening the source, adding to context and checking a citation all need those, so an action could not be added to the card as it stands.
3. **The citation check uses a different list.** The **Passage to check** menu is filled from `props.passages`, which comes from the Search page's results, not from the Evidence desk results above it. After a Find passages read, the user cannot pick one of those results to check.
4. **The readiness line repeats on every card.** "Meaning-based search partly ready · Source discovery ready" describes the folder, not the passage. Every card from the same folder repeats it, which pushes the results apart.
5. **The browser reuses the same renderer.** `WorkbenchEvidenceScreen.tsx:140-152` calls the same `desk.Form` and `desk.Results`, and fills **Passage to check** from the Search results it is given (`passages`), so fixing `evidenceDeskComponents` fixes both hosts.
6. **The form gives no reason when disabled, and checks the folder too late.** VS Code passes `disabled: !!evidence?.busy || !scope.length` (`editorShell.tsx:123`); the browser passes `busy || !capture` (`WorkbenchEvidenceScreen.tsx:142`). `Form` disables its controls with no text. The single-folder rule for file reads, `ORIGIN_READS`, is enforced only when the request is built on submit (`evidenceReads.ts:50,79`).
7. **The browser Impact error text is fixed.** `BrowserImpact.run` maps `tool_disabled` to the "Turn it on in Agent settings" sentence and every other error to "Check the selected folder" (`packages/admin/src/impact/BrowserImpact.tsx:224-228`). Both browser Agent settings pages render `AgentSettings readOnly` (`BrowserProjectPage.tsx:230`, `app.tsx`).
8. **Changed-file input depends on the host.** The browser form offers only pasted paths or a diff (`BrowserImpact.tsx:249-257`). VS Code's Impact view reads Git (`packages/vscode/src/management/impact/impact.ts`). The button label is at `editorShell.tsx:335`.

## Proposed fix

1. **Keep the citation on each row.** Extend `EvidenceRow` with the index ID, the source-relative path, the start and end lines, the publication revision and the content hash, taken from the native hit's `citation` in `projectEvidenceRows`. This is a webview view model, not a wire shape, so it needs no contract decision.
2. **Give each card the Search page's actions,** using the same shared component and handlers:
   - **Inspect passage:** show the source and verification inline, as proposed in [inspect-passage-fix.md](inspect-passage-fix.md);
   - **Open file:** open the original at the cited lines when it is in the workspace and verified;
   - **+ Add to context** and **Pin to brief:** add the passage to the agent conversation;
   - **Check citation:** run the existing citation check on this passage and show the result on the card.
3. **Fill "Passage to check" from the Evidence desk results** as well as from Search, so a just-found passage can be checked without retyping it.
4. **Show folder readiness once.** Put a single "munarium · Meaning-based search partly ready · Source discovery ready" line above the results, and remove it from each card. Keep a per-card note only when that card's folder differs from the others.
5. **Keep the results selectable from the keyboard.** Each card's actions are buttons in reading order, and the selected card is announced.

6. **Wire the same actions in the browser.** Pass the browser's handlers (`port.open`, `onChatContext`) into the shared card from `WorkbenchEvidenceScreen`, so the two Evidence desks match.
7. **Explain the form's state.** When no folder is chosen, show "Choose folders for this window first" with a link to Workspaces (VS Code) or Read scope (browser), instead of a silently disabled form. For the three file reads, check `ORIGIN_READS` when the task changes: default the Folder to the only index when there is one, otherwise show "Choose the folder that holds this file" beside the Folder menu and disable the button until one is chosen. Prefill **Indexed file path** from the selected tree file or result.
8. **Point disabled tools at a place where they can be changed.** Replace the fixed sentences in `BrowserImpact` with `presentError` output for the actual code, shown beside the button. For `tool_disabled`, name the tool and give the same directions the read-only settings page hides under "How to change agent settings" (`settings.tsx:360-361`): "In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings." Keep the form's inputs for retry.
9. **Name the changed-file input by host.** In the browser, title the task "Review pasted changes" and add "To review your working tree directly, open this project in VS Code." In VS Code, when the Git read is refused, offer the same pasted paths or diff input with the same read scope.
10. **Use one name for Impact.** Label the VS Code tools button "Impact and agent facts", matching the Evidence desk button.

Rows that are not passages need their own actions. Symbols, references, outlines and headings from the other Evidence tasks get **Open file** and **Inspect passage** at their cited line. A **Partial evidence** row explains what was left out and links to the folder's coverage. A failed read keeps **Retry**.

## Tests

- A unit test for `projectEvidenceRows`: a native Find passages result yields rows that keep the index ID, path, lines, revision and hash. The expected rows are written out in the test.
- A DOM test: an Evidence desk result card has Inspect passage, Open file, Add to context and Check citation, and each sends the expected message.
- A DOM test that after Find passages, the Passage to check menu lists those results.
- A DOM test that the readiness line appears once for a single-folder result.
- The same card DOM test for the browser `WorkbenchEvidenceScreen`.
- Form tests on both hosts: with no scope the reason is shown; choosing "Show file outline" with "All selected folders" disables the button with the folder reason before submit.
- A `BrowserImpact` test: a `tool_disabled` refusal names the tool and gives the VS Code directions; another refusal shows its own message, not "Check the selected folder".
- A VS Code Impact test: a refused Git read offers pasted paths or diff.
- A screenshot of the revised card for owner approval before implementation.

## Findings covered

The VS Code card defect above was recorded from the owner's report. These audit findings confirm or extend it.

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| AGY-BW-05 | Antigravity | blocker | Browser Evidence desk reuses the same display-only cards |
| OPUS-008 | Opus | major | Browser Evidence desk has no Inspect, Open, Add to context or Check citation |
| grok-known-06 | Grok | major | Evidence cards display-only; Passage to check filled from Search; readiness repeated |
| ASTRA-047 | Astra | major | Disabled-tool message points browser users to read-only Agent settings |
| COP-M11 | Copilot | major | Browser Impact failures collapse to "Check the selected folder" |
| COP-M10 | Copilot | major | Browser changed-file review needs pasted paths or a diff |
| SOL-030 | Sol | major | VS Code Git review has no pasted-input fallback (unconfirmed installed) |
| fable-VWB-20 | Fable | minor | Evidence form disabled with no reason; file paths typed by hand |
| COP-N05 | Copilot | minor | Single-folder file reads refuse only on submit |
| grok-030 | Grok | minor | "Open Management Impact" label differs from the Impact command and button |

# Make context, briefs and claim comparison do what their buttons say

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

## What the user sees

Once evidence is in the agent's context, several controls around it promise more than they do.

- **"+ Add to context" in Conflicts and the review forms adds nothing.** The claim source card in Conflicts, and the source cards in the editorial, run and case review forms, show **+ Add to context** for an item that is already in context. In VS Code the button only switches the agent panel to the **Context** tab. In the browser it re-adds the same item, which changes nothing. With no source chosen, the review buttons jump to Search.
- **Pinned items in VS Code Briefs stop opening.** Clicking a pinned item works only while it is still in the latest search results. After any new search it fails with "The selected Workbench result is no longer current. Search again." at the top of the page. When it does work, it opens the file in an editor instead of showing the pinned excerpt.
- **Two quick clicks can undo each other (VS Code).** Clicking **+ Add to context** and then **Pin** on the same result before the first read finishes can leave the item unpinned or duplicated.
- **Removed items fill the 128-item limit.** Removing an item keeps it for **Restore**, and it still counts. After 128 adds the user sees "Agent chat context holds up to 128 items." and cannot free a slot.
- **VS Code labels everything as from search.** The Context tab reads "N items added from search", including screen readings added from Management.
- **Claim statements go nowhere.** The **Claim statement** fields in Conflicts are shown on the claim cards and then discarded. They are not sent, saved or carried into "Compare remedies →".
- **Edit excerpt has no Cancel (browser).** **Trim excerpt** has **Cancel**; **Edit excerpt** has only **Save excerpt**.
- **A scope change wipes the draft (VS Code and browser).** Changing the window's folders, including from Management, clears the message, history choices and every context item without warning.
- **Terminal: a successful add can read as a failure.** `/evidence add` keeps the excerpt, then tries to prepare a preview. If no agent permission level is known, the command prints an error such as "The selected agent has no verified permission level. Check /mode or choose another client." The excerpt was in fact added.
- **Terminal: the advertised trim form refuses repeated text.** `/evidence trim <number> | <text>` refuses with "Choose text that appears once in the original excerpt." when the text repeats. The start/end form that would work is not in the command list.

## Causes

### Add to context on items already in context

- VS Code Conflicts: `<button onClick={()=>setTab('Context')}>+ Add to context</button>` (`editorShell.tsx:429`).
- Browser Conflicts: `props.onContext(claim)` (`BrowserWorkbench.tsx:371`). `keepExcerpt` finds the existing key and only clears `removed` and merges `pinned` (`BrowserProjectPage.tsx:121-130`). The claim chooser lists only active items (`BrowserWorkbench.tsx:378`), so the call never changes anything.
- Review forms: `editorialScreen.ts:130-133`, `runEvidenceScreen.ts:116` and `caseScreen.ts:314` call `props.add(source)` or, with no source, `props.search()`. Their source is already chosen from context. VS Code's `add` returns `false` unless the item is active, otherwise switches tabs (`editorShell.tsx:509`); the shared buttons ignore the return value.

### Briefs open through the search result list

Briefs sends `{type:'open', id: row.key}` (`editorShell.tsx:384-385`). `openResult` resolves the ID through `location()`, which looks only in `this.state.results` and the current tree (`panel.ts:489-495`). The pinned item's own origin and text, kept in `composer.items`, are not used. The browser's Briefs view reads pinned items from the retained context and shows their text when the search result is gone (`WorkbenchSearchScreen.tsx:343-352`), so this is VS Code only.

### Concurrent adds

`contextResult` checks for an existing item, then awaits `readContextText` (`panel.ts:839-847`). A second message for the same ID during that await also finds no item, allocates a different `nativeId` and reads again. Whichever finishes last replaces the other by ID (`:853`), with its own pin state. The buttons show no pending state. The exact timing on an installed host is unconfirmed (SOL-029).

### The 128-item cap counts removed items

- Browser: `if (context.length >= 128 && !context.some(row => row.key === item.key)) return false;` counts removed rows (`BrowserProjectPage.tsx:122`). Removal only sets `removed: true`.
- VS Code: screen evidence checks `items.length >= 128` (`panel.ts:144`), removed rows included. The search path, `contextResult`, has no cap check at all.
- Terminal: the check also counts removed rows (`live.rs:1443`), but offers `/evidence forget` (`:1485-1489`). `forget` is named only in that error; the command list shows `pin|remove|restore` (`:94`).

### Provenance text

`editorShell.tsx:484` always renders "{n} items added from search". The browser adds "from search" only when no item is screen evidence (`BrowserComposer.tsx:504`).

### Claim statements

`statements` is component state on both hosts (`editorShell.tsx:268`, `BrowserWorkbench.tsx:86`) and is read only by the claim cards (`roleReview.ts:144`). Nothing passes it to the composer, a record or the editorial review draft. This confirms fable-VWB-27's "unconfirmed" note.

### Edit excerpt

`ComposerContext.tsx:47-51` renders the edit textarea and **Save excerpt** only; the trim editor has **Cancel** at `:45`.

### Scope change

VS Code: on any window-scope change the panel sets `this.state = { ...initialState(), generation, query }` (`panel.ts:180-189`). Browser: `BrowserProjectPage` clears `context` when the project scope key changes (`BrowserProjectPage.tsx:63-68`). Discarding scope-bound evidence is deliberate, but nothing tells the user, and the typed message goes with it.

### Terminal

After pushing the item (`live.rs:1461`), `/evidence add` calls `self.edit(cx)`, which calls `prepare` (`:1746-1761`). `prepare` returns errors such as `workbench_edit_mode_unavailable` (`:1779-1780`), and only `PUBLICATION_UNVERIFIED` is turned into a success message (`:1498-1510`). The text trim uses `excerpt_selection` (`:2461-2470`), which refuses non-unique text; the numeric form is parsed at `:1490-1494` but not documented.

## Proposed fix

1. **Name the action after what it does, in one shared helper.** For a source card's context button, derive the label from membership: "Find a source" when none is chosen, "Show in context" when the item is active (select and scroll to it on the Context tab, and announce it), "Restore to context" when it was removed. Use the same helper for the Conflicts claim card and the three review forms on both hosts. Have the review ports return a typed outcome (`shown`, `restored`, `refused` with a reason) and show a refusal beside the button.
2. **Open briefs from the retained item.** Clicking a pinned item in VS Code Briefs shows its saved excerpt and source in place, as the Context tab already does with `inspectContext(row.key)`, with **Unpin** and **Open file**. **Open file** re-reads the saved origin and checks scope and publication before opening.
3. **Serialise adds per result.** Keep a pending entry per result ID in `WorkbenchPanel`. While it exists, a later add or pin updates the pending intent instead of starting a second read, and the result's buttons show the busy state from [add-to-context-fix.md](add-to-context-fix.md).
4. **Count only active items, and let users discard removed ones.** Apply the 128-item cap to items that are not removed, in both hosts and the terminal, and add the cap to the VS Code search path. Keep removed items for **Restore** up to a separate bound, discarding the oldest removed item when that fills. Show "N in context · M removed (restorable)" and a **Forget removed items** action. Add `forget` to the terminal command list. Whether removed items get their own bound is an owner decision.
5. **Describe provenance from each item's origin.** Replace the fixed "items added from search" with a shared function counting search excerpts and screen readings separately ("3 from search · 1 from a screen"), used by both hosts.
6. **Either use claim statements or say they are scratch.** Recommended: pass the claim roles, sources and statements into the editorial draft when **Compare remedies →** opens it, so they fill its first and second options. Otherwise label the section "Scratch comparison · not saved or sent".
7. **Add Cancel to Edit excerpt.** Restore the previous text, close the editor and clear the problem line, as the trim editor does.
8. **Warn before a scope change discards work.** When the scope changes with a non-empty draft or context, keep the typed message as plain text, drop scope-bound items, and show "The window's folders changed. Your message was kept; N context items from the old folders were removed." Scope-bound evidence, previews and sends stay invalidated.
9. **Terminal: report the add and the preview separately.** Print "Evidence added (item N)." first, then, if preparing fails, "Preview not ready: …" with the next step (`/clients`, `/mode`). Document `/evidence trim <number> <start> <end>` beside the text form, with an example, and mention it in the ambiguity error.

## Tests

- DOM tests on both hosts for the shared label helper: none chosen, active, removed. "Show in context" selects the item on the Context tab.
- A VS Code panel test: pin an item, run another search, click it in Briefs; the excerpt is shown with no error.
- A panel test sending `context` then `pin` for the same ID before the read resolves: one item, pinned, one native read.
- Tests on both hosts and the terminal at the cap: remove one item, add one; the add succeeds. **Forget removed items** empties the restorable list.
- A VS Code DOM test with one search item and one screen item: the text names both sources.
- A browser test that **Edit excerpt** then **Cancel** keeps the original text.
- A panel test for a scope change with a typed message: the message survives, scoped items are gone, and the notice appears.
- Terminal tests: `/evidence add` with no permission level reports the add and the preview failure separately; the numeric trim form keeps a repeated phrase.

## Owner decisions

1. Whether removed items keep their own bound for Restore, or are forgotten once the active cap is reached (step 4).
2. Whether claim statements feed the editorial review or stay a labelled scratch view (step 6).

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| AGY-VS-10 | Antigravity | major | VS Code Conflicts "+ Add to context" only switches tabs |
| COP-M09 | Copilot | major | Conflicts add: browser re-adds, VS Code switches tabs |
| fable-VWB-09 | Fable | major | Conflicts and review-source add buttons add nothing |
| SOL-031 | Sol | major | Review add is a tab switch or a silent refusal |
| OPUS-020 | Opus | minor | Claim source add should read "Show in context" |
| ASTRA-026 | Astra | minor | Add acts on an item already in context |
| ASTRA-037 | Astra | minor | Review source cards ask to attach material already attached |
| AGY-VS-11 | Antigravity | major | Pinned brief items resolve only against the latest search |
| ASTRA-025 | Astra | major | Opening pinned evidence depends on the latest results |
| fable-VWB-06 | Fable | major | Pinned items fail after a new search and open the file, not the excerpt |
| SOL-029 | Sol | major | Concurrent adds can overwrite the latest intent |
| ASTRA-027 | Astra | major | Removing an item does not free the 128-item limit |
| SOL-019 | Sol | major | Removed excerpts permanently exhaust the draft |
| SOL-028 | Sol | minor | VS Code labels screen evidence as "added from search" |
| fable-VWB-27 | Fable | minor | Claim statements are never sent or saved |
| AGY-BW-12 | Antigravity | minor | Edit excerpt has no Cancel |
| ASTRA-035 | Astra | major | Scope change discards the draft without notice |
| SOL-041 | Sol | major | Terminal reports a successful add as a readiness failure |
| SOL-042 | Sol | minor | Terminal text trim refuses repeated text; numeric form undocumented |

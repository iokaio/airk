# Make Evidence desk results usable

Status: defect recorded on 13 December 2026 for 1.9.1. No code has changed. The owner approves the fix before work starts.

## What the user sees

In the VS Code Workbench, the owner opened **Evidence desk**, chose **Evidence task: Find passages**, searched munarium for "server" and clicked **Find passages**. The results appeared as a list of cards. Each card has:
- a path as its title, such as "docs/lab/example/lab.py";
- a locator line, such as "munarium · docs/lab/example/lab.py · lines 41–42 · Indexed version 30";
- a readiness line, "Meaning-based search partly ready · Source discovery ready";
- the passage text, such as "class Server:".

A card has no button, link or menu. The user cannot open the file, read more than the snippet, add the passage to the agent's context, pin it to a brief or check its citation. The results are a dead end.

## Cause

The Evidence desk is drawn by `evidenceDeskComponents` in `packages/vscode/src/editorWebview/evidenceDesk.ts`.

1. **The result card has no actions.** `Results` renders each row as an `article` holding the title, the locator, the readiness line and the text. Its only button is **Retry**, shown on a failed read. The Search page's result card (`SearchResult`, in `packages/ui/src/workbench/roleSurface.ts`) has **Inspect passage** and **+ Add to context**; the Evidence desk does not reuse it.
2. **A row keeps too little to act on.** `projectEvidenceRows` reduces each native hit to an `EvidenceRow` holding display text only: folder name, title, location string, text, version label, readiness and coverage. It drops the index ID, the path and line numbers as numbers, the publication revision and the content hash. Opening the source, adding to context and checking a citation all need those, so an action could not be added to the card as it stands.
3. **The citation check uses a different list.** The **Passage to check** menu is filled from `props.passages`, which comes from the Search page's results, not from the Evidence desk results above it. After a Find passages read, the user cannot pick one of those results to check.
4. **The readiness line repeats on every card.** "Meaning-based search partly ready · Source discovery ready" describes the folder, not the passage. Every card from the same folder repeats it, which pushes the results apart.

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

Rows that are not passages need their own actions. Symbols, references, outlines and headings from the other Evidence tasks get **Open file** and **Inspect passage** at their cited line. A **Partial evidence** row explains what was left out and links to the folder's coverage. A failed read keeps **Retry**.

## Tests

- A unit test for `projectEvidenceRows`: a native Find passages result yields rows that keep the index ID, path, lines, revision and hash. The expected rows are written out in the test.
- A DOM test: an Evidence desk result card has Inspect passage, Open file, Add to context and Check citation, and each sends the expected message.
- A DOM test that after Find passages, the Passage to check menu lists those results.
- A DOM test that the readiness line appears once for a single-folder result.
- A screenshot of the revised card for owner approval before implementation.

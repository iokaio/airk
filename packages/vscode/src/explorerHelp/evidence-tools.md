---
id: explorer.evidence.tools
title: Choose evidence tools
route: search/tools
area: explorer
aliases: evidence tools, inspect citation, check citation, code outline, document facts, review tests, strategy planner
related_airk_help: ts-stale, reply-limits
---
# Choose evidence tools

Open **Search → Evidence tools** to choose a guided Code, Documents, Evidence,
Review or Strategies view. These are the existing workflows, not a generic tool
runner. Code, Documents, Evidence, Review and Strategies also have their own
rail destinations. Command entries and deep links remain available.

- **Code:** symbols, textual references and selected-source outline. Written
  references are not resolved cross-file bindings.
- **Documents:** facts with extraction limits and original page/slide/sheet locations.
- **Evidence:** Inspector, Check citations and Indexed changes. Preserve saved-source
  checks, publication/baseline identity, coverage and bounded continuation.
- **Review:** Git staged/worktree changes, bounded impact and test candidates.
  Candidate tests are not executed tests; semantic impact is not complete.
- **Strategies:** Library, Studio and Planner keep their source checks, manual
  handoffs, complete exports and explicit save/import/overwrite safeguards.

Use **Back to Evidence tools**, then **Continue** to return to the last guided
view. In the same window and authority, a direct hub visit retains that view's
inputs and complete result. Changing project/selection/trust invalidates retained
view custody. A reload can remember the inert route, not restore read authority.

The browser hub offers guided Code, Documents, Evidence, Review and Strategies
views using the named sources applied in that browser session. Browser Review
uses explicitly supplied paths or a pasted diff; it cannot observe the editor's
Git worktree. Browser Planner supports file import and complete exports, with
explicit replacement confirmation. Editor-only source opening and local saves
are not simulated. Indexed changes retain the original baseline, filters and
publication across **Load more indexed changes** pages; keep reading while more
pages remain. A changed publication requires a new comparison.

The browser native read form remains available separately and does not adopt a
VS Code window's scope. Choosing a hub entry only navigates; it never
creates/indexes/deletes, executes a query or authorizes an operation.

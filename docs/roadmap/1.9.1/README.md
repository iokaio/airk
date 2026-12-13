# 1.9.1 fixes

Small defects found after the AIRK 1.9.0 release, collected for a 1.9.1 patch. Each file describes one defect: what the user sees, its cause in the code, a proposed fix and the tests that would prove it. Nothing here is fixed yet. The owner approves each fix before work starts.

| File | Defect |
| --- | --- |
| [index-build-display-fix.md](index-build-display-fix.md) | The indexing progress page shows 0 of 0 files and "Preparing changes" during a vector build, so a healthy build looks stuck |
| [agent-discovery-fix.md](agent-discovery-fix.md) | Check installed agents misses agents installed outside fixed Windows folders, never looks for Gemini CLI, and in a browser always shows "Not checked" for connection and sign-in. Agent menus list three, five or six agents from separate hand-written lists |
| [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md) | Browser Management has no Workbench link; the only route is an "Open Workbench" button inside the Project spaces picker, which dead-ends when no project space exists |
| [search-notices-collapse-fix.md](search-notices-collapse-fix.md) | Workbench search shows every partial-outline, truncation and coverage notice in full above the results; collapse them into one expandable section and remove the duplicate "passages scored" line |
| [inspect-passage-fix.md](inspect-passage-fix.md) | Inspect passage seems to do nothing: the source panel is drawn below all results and errors at the top of the page, with no scroll, focus or busy state |
| [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md) | Evidence desk results are display-only cards with no way to inspect, open, add to context or check them |
| [add-to-context-fix.md](add-to-context-fix.md) | Add to context silently fails: the source re-read is refused (most likely a scope mismatch) and the error is shown off-screen, where it also marks the search as failed |

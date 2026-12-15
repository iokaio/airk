# Editor Workbench impact

The Workbench shows Impact on its Evidence page. `../../workbench/impactPanel.ts`
makes the reads there, and `packages/ui/src/workbench/impactResult.ts` draws the
result in VS Code and in the browser.

`workingTree.ts` asks the built-in Git extension for the changes of one folder
and records which matching documents have unsaved buffers. It asks only after
the service confirmed that the window may read the whole folder. When Git cannot
be read, the page takes pasted paths or a pasted diff instead.

`impact.ts` registers the command for the other agent facts and for recorded
activity. Queries run through the verified window session. Results retain the
original arguments, complete native replies and typed refusals. The existing
Workbench exporter copies or saves complete or selected review pages in JSON or
Markdown.

# The earlier VS Code Workbench

These modules render the VS Code Workbench that comes before the shared one. [The shared Workbench](../evidence/README.md) has replaced its pages in the browser. The modules stay until VS Code shows the shared Workbench too, and are then deleted. Some Admin pages still use the helpers in `search.ts`, `disposition.ts` and `runActivity.ts`, and the styles.

`shell.ts` renders the project tree, the cards and the source panel. `searchPage.ts`, `conversation.ts` and `projectTree.ts` make up the editor page, with `shell.css` and `searchPage.css`. `editorialScreen.ts`, `dispositionScreen.ts`, `runEvidenceScreen.ts` and `caseScreen.ts` render the review views through the host's `h()` and hooks.

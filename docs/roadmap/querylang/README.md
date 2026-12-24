# Search expression mockups

These are static illustrations for the [proposal](../querylang.md#how-it-would-look). The Payments folder, code, paths and results are invented. No search runs.

- [find.html](find.html) uses the [browser styles](../../../packages/admin/src/browser.css), including the shared [Workbench CSS](../../../packages/ui/src/evidence/evidence.css). Open it with `#typing`, `#results`, `#correction` or `#builder` and reload. [mock.css](mock.css) styles the help, error and preview. The strip above the header illustrates the host window. The actual browser tab title is `Workbench - AIRK`. The header follows the [browser shell](../../../packages/admin/src/app.tsx). Its Appearance button shows the current choice.
- [editor.html](editor.html) frames the same dialog in a 492 px Secondary Side Bar using [the extension styles](../../../packages/vscode/src/webviews/workbench.css). The [view title](../../../packages/vscode/package.json) carries the Appearance icon. The surrounding editor and window controls are illustrations.
- [terminal.html](terminal.html) shows the [console output](../../../crates/airkctl/src/cli/reads/view.rs). Append `#refusal` for the proposed error.

## Reproduce the PNGs

From the repository root, use Node with an existing Playwright Core installation and its matching private Chromium headless shell. If needed, point `NODE_PATH` to the directory containing `playwright-core`. Use an isolated temporary directory for the browser. The original captures used Windows, Node 24, Playwright Core 1.57.0 and Chromium headless shell revision 1200.

```text
node docs/roadmap/querylang/capture.mjs
```

The [capture script](capture.mjs) loads local files offline, sets the viewport per scene and overwrites the seven PNGs here. Append scene names such as `builder vscode` to limit the run. Inspect the output at normal size. Fonts vary by machine. An overflow warning or a file over 300,000 bytes fails the run.

# VS Code build and development checks

| Command, from the repository root | Result |
| --- | --- |
| `npm run compile --prefix packages/vscode` | Type-checks the extension and its views, then writes `out/`. A receipt in `out/` lets an unchanged build stop early. |
| `npm test --prefix packages/vscode` | Compiles and runs every test in `src/test/`. |
| `node scripts/build-views.cjs --write-help-manifest <file>`, in `packages/vscode` | Writes the list of Help topics that the packaged views contain. |

The tests in `src/test/*.dom.test.mjs` show the compiled views in a private headless Chromium. They need Node only. Set `AIRK_BROWSER` to a Chromium executable. Without it these tests are skipped.

The other tests run in Node with a small stand-in for the VS Code interface, `src/test/fakeVscode.ts`. They start no editor and no AIRK.

Two checks use the real thing and run outside `npm test`:

- `scripts/ui-review/editor-journey.mjs` runs the compiled views against a private AIRK service. [Inputs](../../../scripts/ui-review/README.md#vs-code)
- `scripts/integrated-suite/Invoke-ExtensionSuite.ps1` installs a VSIX in private VS Code profiles. [Cases](../../../scripts/integrated-suite/vscode-extension.md)

<!-- SPDX-License-Identifier: Apache-2.0 -->
# AIRK appearance review

Compile the VS Code extension with `npm run compile --prefix packages/vscode`.
Run `node scripts/appearance-review/capture.mjs before temp/appearance` on
the baseline and use `after` after compiling the revised extension. The
output directory must already exist. The script creates eight PNGs per pass
and refuses to replace existing files.

The shared browser harness renders the extension's bundled Workbench and
Management HTML in an isolated Chromium profile. It supplies a fictional
payout project, catalog results and light and dark VS Code color tokens.
Each baseline pair shows the same renderer because those panels had no
appearance switch. The revised pass checks that each renderer received its
requested mode before capture. The captures cover the webview contents
without VS Code window chrome or a running AIRK Service.

## Project screens

`capture-projects.mjs` captures every screen where a user meets a project:
today's browser Management and Workbench pages, the VS Code pages and the
terminal project picker, each dark and light. `project_console.py` opens the
terminal picker in a pseudoconsole and reuses the renderer in
[`scripts/ui-review/console_theme.py`](../ui-review/console_theme.py). The
existing console drivers could not be called directly, because they need their
own inner process and role boards.

The browser and terminal captures run while the private service from
[`scripts/ui-review`](../ui-review/README.md) is alive. That service has its
own folders, projects and browser profile. Build it as that README describes,
then run from the repository root:

```powershell
$env:AIRK_UI_REVIEW_DRIVER = "$PWD\scripts\appearance-review\capture-projects.mjs"
$env:NODE_OPTIONS = '--import=' + ([uri]"$PWD\scripts\ui-review\fixture-hook.mjs").AbsoluteUri
$env:AIRK_PROJECT_SCREENS = '<existing empty private folder>'
$env:AIRK_PROJECT_PYTHON = '<python.exe with pywinpty, pyte and Pillow>'
cargo test -p airk-cli --no-default-features --features test-i4-fixture --test combined_reads --locked --timings -- --exact combined_reads::ui_review::capture_ui_review --ignored --nocapture
```

`node scripts/appearance-review/capture-projects.mjs editor` adds the VS Code
pages to the same folder. They use the compiled extension and sample data, with
no VS Code window or service. `AIRK_PROJECT_STEPS` limits a run to the named
steps. Later steps use folders and projects that earlier steps make.

With `AIRK_PROJECT_PROPOSALS=1`, the script also draws the proposed version
of each screen over the captured page.
`node scripts/appearance-review/capture-projects.mjs gallery <captures> <output.html>`
puts both beside the matching panel in
[the simplification mockups](../../docs/roadmap/1.9.1/simplification-mockups/README.md)
in one self-contained page.

The run also checks `--for-folder` from the command to the form with folder
names that contain a space, `#`, `&`, `%`, `+` and non-ASCII letters. Every
capture is refused if it shows a local path. Keep the output outside the
repository or in an ignored folder.

## Finished screens

`draw-finished.mjs` draws a screen as it will ship, for the owner's approval
before it is built. `finished/` holds one module for each screen: its
drawings, the differences from the After panel and the fictional data. The
drawings use the product's stylesheet and class names. Today's pages come from
the committed browser assets, opened with the same fictional data.

Extract or check out `docs/roadmap/1.9.1/simplification-mockups`, make an
empty output folder, then run from the repository root:

```text
node scripts/appearance-review/draw-finished.mjs projects|search|editor <empty-folder> <simplification-mockups-folder>
```

The command writes a PNG of every drawing at 1440 by 900 or taller, dark and
light, and one self-contained `index.html`. It refuses a page that shows a
local path outside the fictional folders or that is wider than the window.
Delete a screen's module once the built screen replaces its drawings.

## Built screens

`capture-built.mjs` compares a built screen with its approved drawing. For each
drawing, `finished/projectsBuilt.mjs` (the Projects pages),
`finished/searchBuilt.mjs` (the Search page) or
`finished/editorBuilt.mjs` (the same page in VS Code) gives the fictional
service replies and the steps that bring the product to the same state. Run it
from the repository root, after `npm ci` in `packages/admin` and `packages/vscode`,
and after `npm run compile` in `packages/vscode` for `editor`:

```text
node scripts/appearance-review/capture-built.mjs projects|search|editor <empty-folder> [state name …]
```

The browser product is bundled from its current sources and opened in an isolated
Chromium profile, with no AIRK service. For `editor`, each state opens the
compiled extension's Workbench page in its own private window, with the stand-in
for VS Code that `packages/vscode/src/test/editorFixture.mjs` provides, and no VS
Code window. The drawn VS Code window is left out of the text comparison. Each drawing gives four PNGs, drawn and
built, dark and light, numbered as in the gallery. `differences.json` and the
printed report list the text and controls that only one of the two has. Text
that only changes place is not reported, so look at the pictures too. A state that
has no drawing gives the two built PNGs only. The built comparison uses the search, citation, scope and setup states. The approved drawings remain available to the drawing command.

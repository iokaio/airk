<!-- SPDX-License-Identifier: Apache-2.0 -->
# Browser journey and design captures

These scripts use the browser pages the way a person does: they press visible controls, type at a human pace and wait for what the page shows. Run them from the repository root with Node 22 or later. They use Playwright Chromium, which `AIRK_BROWSER` names by its absolute path, with an empty browser profile of their own.

| Script | Purpose |
| --- | --- |
| `browser-journey.mjs` | The one journey through Admin, the Workbench and Help against a real private service |
| `admin-steps.mjs`, `workbench-steps.mjs` | The steps of a person in the header, Admin, Help and the Workbench. The journey, the captures and the browser tests share them |
| `workbench-private-service.mjs` | A private service with folders and groups of its own, for a check of the editor pages |
| `admin-captures.mjs`, `workbench-captures.mjs` | Pictures of each designed view, wide and narrow, light and dark, from fictional replies |
| `usage-captures.mjs` | Browser and VS Code Management Usage captures at 1440 × 960 and 390 × 960, using the Payments study |

## Downloads page

Run `node scripts/tests/downloads-site-browser.mjs <built-downloads-directory>` to check the built page with desktop and mobile browser profiles and with scripts disabled. The check opens a local HTTP fixture and verifies that it requests only static assets. Add `--pictures <existing-directory>` for the Windows, Mac and Linux captures. For a build of the page before platform suggestions, use `--baseline <existing-directory>` to capture its common view.

## The browser journey

The journey adds the folders of a fictional payout investigation in Admin, makes a group, finds and maps evidence, compares a cited passage with its file, joins short pages, opens a workbook cell and compares the results with the command line. It adds and renames source files to check that nothing is claimed before a refresh. It moves one index to other storage. It then works by keyboard at 200 percent and in high contrast, shares a folder with AI agents and withdraws it again, removes a folder, installs two skills in a private profile and removes one, signs out, and ends with a stopped service. At each step it reads what the page says.

`crates/airk-cli/tests/browser_journey.rs` owns the private service and starts the script. It runs on Windows and uses no installed AIRK:

```powershell
$features = 'airk-cli/test-i4-fixture,airkctl/test-i4-fixture'
cargo build --locked -p airk-cli --bin airksvc -p airkctl --example i4_console --test browser_journey --no-default-features --features $features
$env:AIRK_TEST_I4_CONSOLE = '<absolute path to target\debug\examples\i4_console.exe>'
$env:AIRK_BROWSER = '<absolute path to the chrome.exe of Playwright Chromium>'
cargo test --locked -p airk-cli --test browser_journey --no-default-features --features $features -- --ignored --nocapture
```

The browser and Agent Setup journeys use the debug example `i4_console.exe` from `AIRK_TEST_I4_CONSOLE`. If that variable is unset, `AIRK_ISOLATED_FIXTURE_CLIENT` can point to the same example. The console verifies and binds its private installation record before it runs the owner command. The regular `airk.exe` consults the workstation's registered installation.

The service holds the bundle in `crates/airk-cli/admin-assets`, so run `npm run build --prefix packages/admin` before the first command when a page changed.

A case needs the ones before it. The first failure ends the run and leaves `failed-page.png` and `failed-page.txt` in the folder that the test names. `AIRK_JOURNEY_SKIP` leaves out cases by name, separated by semicolons, while you look into a failure. The report then counts them as not run.

The ignored Rust test `expression_journey_reads_two_pages_in_the_private_browser_and_editor` starts a separate disposable I4 service. It runs the integrated Chromium expression case and the compiled VS Code Workbench over its real session against the same six Python files.

The ignored test `folder_picker_keeps_its_controls_in_the_private_browser_and_editor` uses the same private-service harness for Add folder. It clicks into a synthetic list with 88 children, an indexed folder and a semicolon in one name, at several viewport sizes and display scales in Browser Admin and the compiled Management webview with its live session. Set `AIRK_PICKER_CAPTURES` to an empty private directory to save screenshots. `AIRK_PICKER_REAL_PARENT` optionally names an existing directory containing a `Github` child for a read-only pass.

The ignored test `support_guides_open_in_the_private_browser` follows the Help home links to Report a problem and Join the community. It checks the external link addresses and tab behavior by reading the links without opening them. Set `AIRK_HELP_CAPTURES` to an existing private directory to save PNGs of Help home and the two guides. To capture only one page, set `AIRK_HELP_CAPTURE_PAGE` to `help-home`, `report-a-problem` or `join-the-community`.

## Captures

`node scripts/ui-review/admin-captures.mjs <empty directory> [scene…]` draws the header, Admin and Help. `node scripts/ui-review/workbench-captures.mjs <empty directory> [scene…]` draws the Workbench. Each view is drawn at 1080 × 720 and 390 × 844, in light and dark. The Workbench scene `side-bar` shows the narrowest side bars of an editor, 240 and 300 pixels, also in high contrast. The Workbench pages have a clipboard of their own, so a run never touches yours. The images show the design and prove nothing about a real service. Compare them with the studies in [docs/drastically-simplify](../../docs/drastically-simplify/README.md).

Build Admin and compile the extension before running `node scripts/ui-review/usage-captures.mjs <empty directory> [data empty folder unused partial error]`. It screenshots the sealed browser bundle and compiled Management tab with equivalent hand-written replies.

A whole run takes some minutes. To shorten it, run several processes with different scene names and one directory.

## VS Code

`editor-steps.mjs` uses the pages of the extension as a person does and compares them with the public CLI. Three drivers share these steps:

- `node scripts/ui-review/editor-journey.mjs <airk> <control directory> <journey.json>` runs the compiled pages in Chromium. The compiled extension code carries every call over its own `airk session` to a private service in the temporary directory. The head of the script describes the journey file. The run adds one folder and changes one file in it for a moment, so use a service and a folder that it may change.
- `node scripts/ui-review/editor-live.mjs <debug pair> <empty directory>` starts such a service on Windows, fills it with copies of three fictional folders and runs `editor-journey.mjs` against it. The pair is `airk.exe` and `airksvc.exe` in one directory, from `cargo build --locked -p airk-cli --bin airksvc -p airkctl --bin airk --no-default-features --features airk-cli/test-i4-fixture,airkctl/test-i4-fixture`.
- The [installed extension suite](../integrated-suite/vscode-extension.md) runs them in private VS Code windows.

`node scripts/ui-review/editor-captures.mjs <empty directory> [scene…]` draws each designed view of the extension from fixture replies, in the size of its side bar or tab, in dark, light and high contrast. The images show the pages without the frame of VS Code and prove nothing about a real service.

These scripts need `npm run compile` in `packages/vscode` first, and `AIRK_BROWSER` set to a Chromium.

## Signed portable browser evidence

`portable-evidence.mjs` is used by `check-package-installs.py` for the private-storage and two-copy cases. Supply `--portable-browser-profile` naming a dedicated Chromium profile started with `--remote-debugging-port=0`, `--enable-automation` and its explicit `--user-data-dir`. The test desktop must route the normal `rk open admin` browser entry to that profile. The driver checks the browser command line and the exact copy's local address before using the page. It approves only the private fixture, checks an actual Workbench citation, and compares it after restarting or stopping another copy. The helper never reads or emits the browser entry credential.

Run `node scripts/ui-review/folder-save-captures.mjs <empty directory> before` on the base and with `after` on the candidate. Build Admin and compile the extension for each input. The script uses fixture replies to capture folder-save, stale-selection and interrupted-read messages in the browser and editor. Use `corrections` to capture the changed index cards and Git exclusion Help.

For the G4–G6 review, run `node scripts/ui-review/feedback-1104-captures.mjs <empty directory> before` on the base and run it with `after` on the candidate. Compile the extension first. The script drives the browser and compiled editor pages with fictional replies and writes light and dark PNGs of the preview, freshness, refresh, and Help screens.

Run `node scripts/ui-review/rebuild-captures.mjs <empty directory> before` with the previously built Admin and extension. After building the candidate, run it with `after` to capture the folder status when a rebuild waits for its source or refuses missing storage. Browser and Management use equivalent fixture replies, in light and dark.

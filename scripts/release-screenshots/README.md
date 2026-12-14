<!-- SPDX-License-Identifier: Apache-2.0 -->
# Release screenshots

These scripts capture the four fixture images listed below. The [published 1.9 gallery](../../docs/releases/release-1.9.0.md#screenshots) selected five images, including VS Code Management. Use the [release manifest](https://github.com/iokaio/airk/releases/download/v1.9.0/release.json) for the assets distributed with the release.

| File | Surface | Harness reused |
| --- | --- | --- |
| `airk-admin-web.png` | Admin in the browser, fixture project Records | Installed Admin in private Edge, after checking the fixture overview |
| `airk-workbench-web.png` | Browser Workbench search on the indexed fixture | Private Edge over CDP and the integrated suite's Workbench search helper |
| `airk-workbench-vscode.png` | Workbench in VS Code with the candidate VSIX in the default AIRK style | Installed VSIX in a private VS Code window driven through the `EditorCase` profile and CDP |
| `airk-workbench-console.png` | `airk workbench` console search, 120 columns, dark | The ConPTY, pyte and Pillow driver in `scripts/ui-review` |

## Inputs and outputs

The full capture runs on Windows. Rebuild and check the Admin bundle from the source being promoted before running it. The installed Workbench captures need

- the absolute CLI path and setup receipt installation ID of the registered disposable seed;
- the matching test-support debug client used as `-SignInAirk` by the browser suite;
- the absolute path to Microsoft Edge, supplied as the `--edge` argument;
- the candidate VSIX and its SHA-256, and the `Code.exe` to drive;
- a console Python environment with pywin32, pywinpty, pyte and Pillow;
- `npm ci --prefix scripts/integrated-suite --ignore-scripts`;
- a new run folder **outside your user profile**, such as `D:\airk-screenshots\run-1`.

The run folder holds the fixture source, its index data, private receipts, `summary.json` and the staged images. A failed web capture writes `web-failure.txt` and `web-failure.html` there with the page text and DOM. A timed-out capture identifies the step in `web.log`. The run folder and failure evidence stay private. On success the four PNGs are copied to `site/screenshots/`, replacing nothing unless you pass `--replace`. Commit all four PNGs to the exact source tree being promoted. The GitHub release checks them before signing and publishes them under the same names, with digests in `SHA256SUMS`. Pages and the Marketplace publication check fetch the published PNGs.

## Content and privacy

The scripts index only the fictional payout fixture from `scripts/integrated-suite/agent_turn_suite.py` (`FIXTURE`), under a new index named `payout-demo-<random>`. They never read munarium or any other indexed folder. Every installed view is scoped to the fixture project. Each capture rejects visible local paths, including Windows drive paths, network share paths and home directories, before writing its PNG. Browser and editor checks use viewport text, displayed control values and selected option labels. The browser closes the project tree disclosures before capturing Search. The installed views also reject the catalog names and paths that the coordinator reads as forbidden text. The release Admin PNG shows Records from the installed fictional project after its overview confirms project coverage. The fixture index and its index set are retired at the end of every run, including failed runs.

## Capture Admin or compare project pages

Run `node scripts/release-screenshots/capture-project-pages.mjs <existing-output-directory>` to capture each browser project page against fictional data. The script loads the sealed assets from the current checkout. Pass `--assets-dir <sealed-assets>` to compare an earlier bundle against the same fixture. Add `--overview-only` to write `airk-admin-web.png` from the styled project overview. The capture opens an isolated browser profile and requires no native service.

## Run

The private VS Code home starts with valid runtime arguments. The capture opens AIRK through the normal command palette, clears any startup notifications and refuses a window with a visible toast or an Extension Development Host title.

Preview the plan first, then run it as the verified human account:

```powershell
python -B scripts/release-screenshots/capture.py --what-if --airk $airk --disposable-install-id $fixtureInstallId --sign-in-airk $debugClient --edge $edge `
  --vsix $vsix --vsix-sha256 $vsixSha256 --editor $code --directory D:\airk-screenshots\run-1
& $env:AIRK_TEST_UI_PYTHON -B scripts/release-screenshots/capture.py --airk $airk --disposable-install-id $fixtureInstallId --sign-in-airk $debugClient --edge $edge `
  --vsix $vsix --vsix-sha256 $vsixSha256 --editor $code --directory D:\airk-screenshots\run-1
```

Run it after the gate passes on the final installed build. It sends no agent turn and makes no paid call. Review the four images before committing them, and record the run in the Workbench ledger.

With `AIRK_TEST_BROWSER_FIXTURES=1` and a checked private Windows temporary root, set `AIRK_BROWSER` to the absolute path to `msedge.exe` and run `node --test scripts/release-screenshots/capture-web.test.mjs` to check that the installed browser waits for the exact fixture title in the region Folders in this project before capturing the Workbench PNG, and that a failed capture retains private evidence.

A source preview shows placeholders for pending captures. From 1.9.0, the hosted release preflight names every missing or invalid screenshot and assembly verifies the images again. Capturing the PNGs is a release input preparation step with an installed Windows candidate. The hosted release consumes those reviewed files directly from its checkout.

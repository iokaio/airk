<!-- SPDX-License-Identifier: Apache-2.0 -->
# Release screenshots

These scripts capture the four product screenshots that the downloads page, the GitHub release and the VS Code Marketplace listing show:

| File | Surface | Harness reused |
| --- | --- | --- |
| `airk-admin-web.png` | Admin in the browser, fixture project overview | Private Edge over CDP from `scripts/integrated-suite/browser-*.mjs` |
| `airk-workbench-web.png` | Browser Workbench search on the fixture | Same Edge session and the suite's Workbench search helper |
| `airk-workbench-vscode.png` | Workbench in VS Code with the candidate VSIX in the default AIRK style | `EditorCase` from `scripts/integrated-suite/extension-window.cjs` |
| `airk-workbench-console.png` | `airk workbench` console search, 120 columns, dark | The ConPTY, pyte and Pillow driver in `scripts/ui-review` |

## Inputs and outputs

The capture runs on Windows against an installed AIRK. It needs:

- the installed `airk.exe`;
- the matching test-support debug client used as `-SignInAirk` by the browser suite (gate runbook step P4);
- the candidate VSIX and its SHA-256, and the `Code.exe` to drive;
- the console Python from gate runbook step P3, with pywin32, pywinpty, pyte and Pillow;
- `npm ci --prefix scripts/integrated-suite --ignore-scripts` (gate runbook step P2);
- a new run folder **outside your user profile**, such as `D:\airk-screenshots\run-1`.

The run folder holds the fixture source, its index data, private receipts, `summary.json` and the staged images. A failed web capture writes `web-failure.txt` and `web-failure.html` there with the page text and DOM. A timed-out capture identifies the step in `web.log`. The run folder and failure evidence stay private. On success the four PNGs are copied to `site/screenshots/`, replacing nothing unless you pass `--replace`. Commit all four PNGs to the exact source tree being promoted. The GitHub release checks them before signing and publishes them under the same names, with digests in `SHA256SUMS`. Pages and the Marketplace publication check fetch the published PNGs.

## Content and privacy

The scripts index only the fictional payout fixture from `scripts/integrated-suite/agent_turn_suite.py` (`FIXTURE`), under a new index named `payout-demo-<random>`. They never read munarium or any other indexed folder. Every view is scoped to the fixture project. Before each capture, the scripts compare the visible text with the names and roots of every other index and project in the catalog, and with your user name and profile path. If any of them appears, that surface is not captured and the run fails, so no screenshot is copied. The fixture index and its index set are retired at the end of every run, including failed runs.

## Run

Preview the plan first, then run it as the verified human account:

```powershell
python -B scripts/release-screenshots/capture.py --what-if --airk $airk --sign-in-airk $debugClient `
  --vsix $vsix --vsix-sha256 $vsixSha256 --editor $code --directory D:\airk-screenshots\run-1
& $env:AIRK_TEST_UI_PYTHON -B scripts/release-screenshots/capture.py --airk $airk --sign-in-airk $debugClient `
  --vsix $vsix --vsix-sha256 $vsixSha256 --editor $code --directory D:\airk-screenshots\run-1
```

Run it after the gate passes on the final installed build. It sends no agent turn and makes no paid call. Review the four images before committing them, and record the run in the Workbench ledger.

With `AIRK_TEST_BROWSER_FIXTURES=1` and a checked private Windows temporary root, run `node --test scripts/release-screenshots/capture-web.test.mjs` to check the overview ready signal, both PNGs and failure evidence in private Edge.

A source preview shows placeholders for pending captures. From 1.9.0, the hosted release preflight names every missing or invalid screenshot and assembly verifies the images again. Capturing the PNGs is a release input preparation step with an installed Windows candidate. The hosted release consumes those reviewed files directly from its checkout.

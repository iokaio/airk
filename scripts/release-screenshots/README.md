<!-- SPDX-License-Identifier: Apache-2.0 -->
# Release screenshots

AIRK 1.10 uses three dark-theme product screenshots. The same PNGs appear on the downloads page, in GitHub Releases and in the Marketplace README.

| File | Screen |
| --- | --- |
| `airk-admin-web.png` | Browser Admin showing three Ready folders, with watching on and the fictional service shared with local MCP clients |
| `airk-workbench-web.png` | Browser Workbench showing a Find results page and a cited Python passage |
| `airk-workbench-vscode.png` | The same Workbench in a real private VS Code window, with the installed candidate VSIX |

`capture.py` owns the registered Windows run. It requires a fresh disposable installation in the per-user slot. It verifies the seed ID and installed version before adding folders. The candidate VSIX goes in a new private VS Code profile and its digest is checked before installation. Run the capture only during an authorized disposable turn. A personal installation or a portable ZIP does not qualify.

`payout-fixture.json` holds the fictional service, web client and documentation. The capture waits for three current indexes, temporarily shares the service folder, and searches its workspace group. On exit it removes the group, the three folders, the stored indexes and the fixture files. No real agent setup runs. Rendered text is checked on both sides of each capture. The only allowed local paths are the three fictional folder roots. The editor check refuses visible notifications and extension development windows.

## Run on Windows

Supply the verified human shell, Node, Playwright Chromium in `AIRK_BROWSER`, the installed CLI and its disposable installation ID, the matching test-support CLI for the browser entry, the candidate VSIX and SHA-256, and the path to `Code.exe`. Use two separate new directories outside the user profile. For the approved AIRK 1.10.0 capture, use `D:\airkinstallers\payout-demo` for the fictional fixture and put the run logs in private scratch.

```powershell
$env:AIRK_BROWSER = $chromium
$fictionalDirectory = 'D:\airkinstallers\payout-demo'
$capture = @(
  '--version', '1.10.2', '--airk', $airk, '--disposable-install-id', $fixtureInstallId,
  '--sign-in-airk', $debugClient, '--vsix', $vsix, '--vsix-sha256', $vsixSha256, '--editor', $code,
  '--directory', $runDirectory, '--fixture-directory', $fictionalDirectory, '--output', $proposedImages
)
python -B scripts/release-screenshots/capture.py @capture --what-if
python -B scripts/release-screenshots/capture.py @capture
```

The `--vscode-only` option recaptures the VS Code image while retaining the existing browser pictures. Review the proposed images before copying them to `site/screenshots/` and `docs/design/screens/release-1.10/`. The two copies must be byte-identical. The GitHub release includes the three product screenshots in `SHA256SUMS`. Older releases retain their original versioned listings.

## Private content trial

`capture-private.mjs` is the driver for the ignored `release_screenshots_use_the_private_browser_and_editor` test in `crates/airk-cli/tests/browser_journey.rs`. It uses the private I4 test service and the compiled editor webview in Chromium. Set `AIRK_RELEASE_SCREENSHOT_ROOT` to a private receipt directory, `AIRK_RELEASE_SCREENSHOTS` to an empty child directory and `AIRK_RELEASE_FIXTURE_ROOT` to an empty short fictional directory outside the user profile. Use the matching I4 console and `AIRK_BROWSER` as described in [UI review](../ui-review/README.md). The webview trial helps review content. The final VS Code image is captured by `capture.py` from the actual application.

## Offline checks

```powershell
node --test scripts/release-screenshots/capture-web.test.mjs scripts/release-screenshots/capture-vscode.test.mjs scripts/release-screenshots/visibleText.test.cjs
python -B scripts/tests/test_release_screenshots.py
```

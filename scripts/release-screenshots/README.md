<!-- SPDX-License-Identifier: Apache-2.0 -->
# Release screenshots

These scripts capture the four product screenshots of a release. A release publishes them beside its packages, and the downloads page shows them. The [release manifest](https://github.com/iokaio/airk/releases/download/v1.9.0/release.json) of 1.9.0 names the images of that release, which had other screens.

| File | Screen | Captured by |
| --- | --- | --- |
| `airk-admin-web.png` | Admin in the browser with the fixture folder | `capture-web.mjs` in a private Chromium |
| `airk-workbench-web.png` | The Workbench in the browser with a search in the fixture folder | The same browser |
| `airk-workbench-vscode.png` | The Workbench in the Secondary Side Bar of VS Code, with the same search | `capture-vscode.mjs` with the candidate VSIX in a private VS Code window |
| `airk-admin-vscode.png` | Admin in an editor tab of VS Code | The same window |

Both capture scripts use the page through the steps in [`scripts/ui-review`](../ui-review/README.md).

## Inputs and outputs

The capture runs on Windows, after the release gate has passed on the installed build. It needs

- the absolute CLI path and the setup receipt installation ID of the registered disposable seed;
- the matching test-support debug client (`--sign-in-airk`), which gives the private browser its sign-in address;
- `AIRK_BROWSER`, set to the absolute path of Playwright Chromium;
- the candidate VSIX and its SHA-256, and the `Code.exe` to drive;
- a new run folder **outside your user profile**, such as `D:\airk-screenshots\run-1`.

The run folder holds the fixture folder, the logs of both captures, `summary.json` and the staged images. A failed web capture writes what the page showed to `web-failure.txt`. The run folder stays private.

On success the four PNGs are copied to `site/screenshots/`. Pass `--replace` to overwrite images that are there. Review all four, then commit them to the source tree that is being released. The GitHub release checks them before signing, publishes them under the same names and lists them in `SHA256SUMS`. A source preview of the downloads page shows a placeholder for each image that is missing.

## Content and privacy

`capture.py` writes a small fictional payout export into the run folder and adds that folder as `payout-demo-<random>`. When the run ends, also after a failure, it removes the folder and deletes the index that a removal keeps. It uses no other folder, starts no agent and makes no paid call.

Each capture reads the visible text before and after it takes the picture. It refuses a picture that shows a Windows drive path, a network share, a home directory, the name or path of another indexed folder, another group or your account name. The only local path it accepts is the fixture folder, which Admin shows. `visible-text.json` holds the pattern, and `visible-text-cases.json` holds examples for its test.

The VS Code capture also clears the notifications and refuses a window that still shows one or that runs an Extension Development Host.

## Run

Look at the plan first, then run it as the verified human account:

```powershell
$env:AIRK_BROWSER = $chromium
python -B scripts/release-screenshots/capture.py --what-if --airk $airk --disposable-install-id $fixtureInstallId --sign-in-airk $debugClient `
  --vsix $vsix --vsix-sha256 $vsixSha256 --editor $code --directory D:\airk-screenshots\run-1
python -B scripts/release-screenshots/capture.py --airk $airk --disposable-install-id $fixtureInstallId --sign-in-airk $debugClient `
  --vsix $vsix --vsix-sha256 $vsixSha256 --editor $code --directory D:\airk-screenshots\run-1
```

These tests need no installation:

```powershell
node --test scripts/release-screenshots/capture-web.test.mjs scripts/release-screenshots/capture-vscode.test.mjs scripts/release-screenshots/visibleText.test.cjs
python -B scripts/tests/test_release_screenshots.py
```

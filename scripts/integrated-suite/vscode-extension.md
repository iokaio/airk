<!-- SPDX-License-Identifier: Apache-2.0 -->
# The extension in real VS Code windows

`Invoke-ExtensionSuite.ps1` installs a reviewed VSIX in private editor profiles and uses it as a person does: it presses visible controls, types, runs commands from the Command Palette and waits for what the window shows. Each case has its own profile, extension folder and pictures. The suite never opens your normal profile.

| Case | Needs an installed AIRK | What it shows |
| --- | --- | --- |
| `setup` | no | On a computer without AIRK the extension activates and offers setup once. **Not now** installs nothing. The three views still say how to set AIRK up, and a new window does not ask again. |
| `update` | no | A newer version appears beside the running one. The open Workbench and Admin go on with it, the window stays open and Admin keeps one tab. |
| `views` | yes | The folder list, the Workbench in the Secondary Side Bar and the Admin tab show what the CLI answers. |
| `investigation` | yes | Overview, Find, the preview, the citations, the copied command and Map change. The files, positions, order, revisions and coverage are those of the CLI. **Open original** then shows the cited file and selects its lines in the editor, beside the list. |
| `search-expression` | yes | Find corrects a qualifier in the expression, shows the same second page as the CLI and opens the cited line. Use a scope with at least five Python text hits for `root`, such as the qualification fixture. This case omits screenshots from its receipt. |
| `map-change` | yes | Map change from a selected symbol with its keys, then from the Command Palette with a file that is not saved. Both times the page shows the map of the CLI, and a target without one fails. |
| `service` | yes | After the service stops, the person opens a result preview. The interrupted read shows the banner and **Start service**, and the displayed results stay. **Start service** starts another process, and a restart follows. Each time the earlier results go, and the page reads the question again. |
| `review` | without it, or another version | Setup reads what the installer would do, is declined, and is opened again later. The record of the installation, its programs and the running services stay as they were. |
| `removal` | yes | VS Code removes the extension. The same service process still answers the CLI with the same results. |
| `upgrade` | yes | The extension of an earlier release is replaced by the candidate, and the window shows the candidate after a reload. |

The steps in the pages are those of [`editor-steps.mjs`](../ui-review/editor-steps.mjs). [`editor-journey.mjs`](../ui-review/README.md#vs-code) runs the same steps without a VS Code window. [`editor-window.mjs`](editor-window.mjs) starts, reads and closes the windows.

## Run it

`setup` and `update` need only the VSIX. In `setup` the extension looks for AIRK in an empty folder instead of your user account. In `update` native execution is off. So both cases leave an installed AIRK alone.

```powershell
.\scripts\integrated-suite\Invoke-ExtensionSuite.ps1 -Vsix $candidateVsix -VsixSha256 $reviewedSha256 -Case setup, update
```

The other cases use the AIRK of the user account. Install the [disposable seed](README.md) of the same version there, add the folders of the journey and wait until they are ready. Then name the installation and the journey file:

```powershell
.\scripts\integrated-suite\Invoke-ExtensionSuite.ps1 -Vsix $candidateVsix -VsixSha256 $reviewedSha256 `
  -Airk $seedCli -DisposableInstallId $seedInstallId -Journey journey.json
```

`service` stops, starts and restarts the disposable service, and leaves it running. The other cases only read. The journey file names what the service holds:

```json
{ "scope": "group:Payments", "question": "settlement date", "target": "settlement_date",
  "folder": "Exporter", "source": "src/csv.rs", "line": 87, "symbol": "settlement_date" }
```

- `scope` is the group or folder that the investigation chooses. The question must have a result there, one of them in a text file with line numbers.
- `source`, `line` and `symbol` name a place in `folder` where the symbol is written. Its name must be one word for VS Code. `airk map` must find a relationship for `symbol` in `folder`, and for `target` in `scope`.

`review` is not in the default selection, because it needs another computer state. On an account without AIRK, run it with the VSIX alone. To review an upgrade, install a disposable seed of an earlier version and name it. The VSIX must hold its installer, and the case never approves anything:

```powershell
.\scripts\integrated-suite\Invoke-ExtensionSuite.ps1 -Vsix $candidateVsix -VsixSha256 $reviewedSha256 -Case review
.\scripts\integrated-suite\Invoke-ExtensionSuite.ps1 -Vsix $candidateVsix -VsixSha256 $reviewedSha256 -Case review `
  -Airk $earlierCli -DisposableInstallId $earlierInstallId
```

`upgrade` is not in the default selection either. It also needs `-PreviousVsix` and `-PreviousVsixSha256`, and a release that [`extension-inventory.py`](extension-inventory.py) knows: 1.8.230 or 1.9.0.

The windows are visible for a short time. Do not use the keyboard or the mouse in them. Receipts and pictures are in a new folder under `temp/integrated-suite`: `summary.json` names the version, the VSIX digest, the source commit, and the result and duration of each case. A failed case keeps `failure.png` when its receipt includes screenshots.

## Check the suite itself

`node --test scripts/integrated-suite/extension-suite.test.mjs` checks the parts that need no window. With `AIRK_TEST_EDITOR` set to `Code.exe` it also runs `setup` and `update` on the compiled extension of this checkout, before a VSIX exists.

<!-- SPDX-License-Identifier: Apache-2.0 -->
# VS Code extension on the installed service

Use a supported VS Code release and the reviewed 1.8.216 VSIX or 1.8.217 universal VSIX. Set `$smokeRoot` to `smoke_root` in the CLI section 4 summary. Verify the profile and extension directory are fresh, human-owned paths below the checkout's ignored receipt root. Run from the AIRK checkout.

```powershell
$code = (Get-Command code.cmd -ErrorAction Stop).Source
$profile = Join-Path $PWD 'temp/integrated-suite/editor/user-data'
$extensions = Join-Path $PWD 'temp/integrated-suite/editor/extensions'
$vsix = 'D:\airkinstallers\airk-1.8.216.vsix'
$repo = 'D:\code\github\munarium'
$workspace = Join-Path $PWD 'temp/integrated-suite/editor/munarium.code-workspace'
@{ folders = @(@{ path = $repo }, @{ path = $smokeRoot }) } |
    ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $workspace -Encoding utf8
& $code --user-data-dir $profile --extensions-dir $extensions --install-extension $vsix
& $code --user-data-dir $profile --extensions-dir $extensions --new-window $repo
& $code --user-data-dir $profile --extensions-dir $extensions --new-window $workspace
```

1. **7.1–7.2.** Capture the `--list-extensions --show-versions` result from the same profile. Capture the verified 1.8.217 service connection and both indexes' names and readiness in the multi-root AIRK view. A service installation offer fails 7.1.
2. **7.3.** Search for `pin_matrix_root` and open an indexed citation. Confirm source path and line in the editor. Select that identifier and run **AIRK: Search selection in Workbench (v2)**. Capture its result and citation. Use the read-only search commands and leave any Workbench turn unsent.
3. **7.4.** Close the private VS Code windows. Reopen the workspace with the same two profile parameters. Compare the service install ID and an existing private search/history entry with the first window's evidence.
4. **7.5.** Close the private windows and run the following command. Capture process inventories before opening VS Code and after uninstall. Require the same healthy service and no new editor-owned helpers after the private windows leave.

```powershell
& $code --user-data-dir $profile --extensions-dir $extensions --uninstall-extension iokaio.airk
airk service health --output json
```

The [native editor harness](../check-native-editor.cjs) is a supplementary private-fixture check when a reviewed extension stage or VSIX carries the native test runtime and the extension's compiled `out/test` files already exist. It provisions its own fixture service. It cannot establish 7.1–7.5 against the workstation's running installation. The harness takes paths to `Code.exe`, its real `cli.js`, and the approved stage or fixture VSIX. It supplies separate `--user-data-dir` and `--extensions-dir` paths itself under `artifacts/editor-qualification/`.

```powershell
$editor = 'C:\Program Files\Microsoft VS Code\Code.exe'
$editorCli = 'C:\Program Files\Microsoft VS Code\resources\app\out\cli.js'
node scripts/check-native-editor.cjs $editor $editorCli $vsix
```

Capture the harness exit, elapsed time and output only when its fixture prerequisites apply. Keep the installed-service evidence in `temp/integrated-suite/`.

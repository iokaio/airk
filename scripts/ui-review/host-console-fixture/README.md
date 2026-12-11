# Private editor host capture fixture

The fixture runs compiled AIRK host commands in a disposable VS Code window with fictional scoped replies. The controls use the native VS Code UI. The fixture does not start an AIRK client or access the installed service.

Compile the extension first. From the repository root, supply the absolute path to Code.exe and an existing, empty directory under this worktree's `temp` whose name starts with `host-visible`.

```powershell
node scripts/ui-review/capture-host-console.mjs $CodeExe $CaptureDirectory
```

The driver stages the compiled extension and its local parser dependency under the fixture extension so Code correctly attributes notifications to AIRK. It creates the two private editor profiles, extensions folders and fictional workspace under that capture directory. It captures Dark Modern and Light Modern, saves screenshots and a private receipt, and closes the Code job after each palette. Pass `--follow-up` after the output directory to capture the scope, confirmation, removal and export follow-ups. For follow-ups, set `AIRK_HOST_REVIEW_SID` to the verified execution SID before running the driver. The driver captures the Windows save dialog only when it belongs to the private Code process. It selects a fictional filename and cancels without writing a bundle. Pass `--save-only` to capture only that file dialog over the Local records view. Pass `--reconnect-only` to capture the separate repair and removal confirmations and the resulting notice over the Impact view. Pass `--reconnect-confirmations` to capture only N10 and N10a. This selection chooses Keep entries after capture and uses the fictional `C:\Projects\Coastal Atlas` configuration path. Code starts with fresh agent homes inside each private capture profile. Pass `--import-only` to capture the bookmark handoff notification. Pass `--audit-only` to capture launcher recovery, the legacy terminal command warning, the setup notice and review, and the saved-record pickers. This selection simulates a stopped service and a legacy shim error in the private editor and calls the normal handlers. The status-bar text `Host review fixture ready` belongs to the fixture and is absent from the product.

Pass `--management-audit` to capture the reviewed activity-removal dialog,
an oversized Management request, and a failed saved-record browser handoff.
The capture checks the recovery destinations in the real editor and cancels
the reviewed removal. The fixture supplies fictional session receipts and
refuses any attempt to apply a removal. Use `--management-activity` to
capture only the activity-removal dialog.

Pass `--workbench-full-access` to recapture Workbench 46 with a fictional
display root. This uses the compiled Workbench controller and a native VS Code
warning. It keeps the private profile and agent homes inside the capture folder
and cancels without changing any permissions. No service or agent is started.

## Private live-service checks

The I4 launcher can run the compiled host command handlers with a real service and CLI. The driver supplies editor selections and local picker responses through its test seam. It retains the exact private I2 and owner CLI replies, projected result states and command prompt arguments. The separate native capture run supplies editor chrome evidence.

The framed client and one-shot CLI point all three vendor variables at the fresh I4 vendor directory required by the debug companion, with separate empty fallback profile directories inside the private service root. It checks the resolved directories before starting the client or invoking an agent command. The receipt records the isolated homes. Keep skill commands out of this fixture until their native OS home can also be isolated. Run the profile guard regression with `node --test scripts/ui-review/host-console-fixture/agent-profiles.test.mjs`.

Compile the extension and matching debug service, CLI and `i4_console` example. Use a checked private temporary directory as required by the combined-reads fixture. Set `AIRK_TEST_I4_AIRKCTL` to the absolute path of the private `i4_console.exe`, `AIRK_TEST_UI_NODE` to the pinned Node executable and `AIRK_UI_REVIEW_HOST_CONTROLS=1`. Set `AIRK_HOST_CONTROL_RECEIPT` to a fresh absolute file path under `temp/host-console` in the worktree. Set `AIRK_HOST_CONTROL_GIT` to the absolute Git executable. The fixture uses it only to prepare a fictional project that satisfies the existing recovery-copy checks for agent configuration edits. Run the ignored `combined_reads::ui_review::capture_ui_review` test. The launcher shuts down its own service after the assertions. This selection opens no editor and runs no agent. The Local records handoff opens a private headless browser to check the existing authenticated `airk open --path` destination. The driver retains the final path only. Set `AIRK_HOST_TERMINAL_CONTROLS=1` and `AIRK_TEST_UI_PYTHON` to the absolute Python runtime with pywin32 to exercise the real Win32 terminal controls on the same service. The terminal driver runs in a hidden console and records its observations in `terminal-controls.json` beside the host receipt. It reads fictional retained commands and their recorded coverage gap, inspects a transferred review note, and prepares a preview without sending. The host receipt compares the exported manifest to the record list and verifies that a concurrent configuration change prevents removal of the reviewed entry.

With the visible capture lane, additionally set `AIRK_HOST_CONSOLE_CAPTURE_RECEIPTS=1`. The same fixture opens one disposable conhost window at a time, uses 80 and 120 columns in the two terminal palettes, and captures the actual foreground console Activity, record and import receipts. Use the selected fixture Python runtime with pywin32 and set `AIRK_HOST_CAPTURE_POWERSHELL` to the verified PowerShell executable for native screen capture. Keep the PNGs and matching visible-cell observations in the private `console-captures/` folder beside the host receipt. Each window exits after its last observation.

For the console audit captures, build the `airkctl` library tests with `test-support`. With the visible capture lane, run `python -B scripts/ui-review/host-console-capture.py --audit <debug-libtest.exe> <sha256> <empty-private-directory>`. Set `AIRK_HOST_CAPTURE_POWERSHELL` as above. The local renderer fixture reads fictional typed case, activity and saved-search receipts. It starts no service or agent. It captures the owned console client and writes matching visible-cell transcripts at 80 and 120 columns in both palettes, then closes each conhost. Set `AIRK_HOST_CONSOLE_CAPTURE_SCENE` to one of the audit scene names to capture only that row.

For the Draft evidence and sent-screen activity audit, run the same command with `--screen-evidence` in place of `--audit`. The console issues the normal related-code read, attach, list and export commands against a fictional local I1 endpoint. It checks the exact export and prepared attachment and then shows the production Draft evidence and turn activity views. The run starts no installed service or agent and records two scenes in both palettes and widths.

For the compiled result panel, run `node --test packages/vscode/src/test/resultPanel.dom.test.mjs` with `AIRK_HOST_RESULT_CAPTURES` set to a checked directory under worktree temp. Optionally set `AIRK_HOST_RESULT_CAPTURE_SCENE` to one test scene, such as `editor-agents-result`. The headless run still checks every panel state and writes only the selected images.

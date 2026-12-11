# Private editor host capture fixture

The fixture runs compiled AIRK host commands in a disposable VS Code window with fictional scoped replies. The controls use the native VS Code UI. The fixture does not start an AIRK client or access the installed service.

Compile the extension first. From the repository root, supply the absolute path to Code.exe and an existing, empty directory under this worktree's `temp` whose name starts with `host-visible`.

```powershell
node scripts/ui-review/capture-host-console.mjs $CodeExe $CaptureDirectory
```

The driver stages the compiled extension and its local parser dependency under the fixture extension so Code correctly attributes notifications to AIRK. It creates the two private editor profiles, extensions folders and fictional workspace under that capture directory. It captures Dark Modern and Light Modern, saves screenshots and a private receipt, and closes the Code job after each palette. Pass `--follow-up` after the output directory to capture the scope, confirmation, removal and export follow-ups. For follow-ups, set `AIRK_HOST_REVIEW_SID` to the verified execution SID before running the driver. The driver captures the Windows save dialog only when it belongs to the private Code process. It selects a fictional filename and cancels without writing a bundle. Pass `--save-only` to capture only that file dialog over the Local records view. Pass `--reconnect-only` to capture the separate repair and removal confirmations and the resulting notice over the Impact view. Pass `--import-only` to capture the bookmark handoff notification. The status-bar text `Host review fixture ready` belongs to the fixture and is absent from the product.

## Private live-service checks

The I4 launcher can run the compiled host command handlers with a real service and CLI. The driver supplies editor selections and local picker responses through its test seam. It retains the exact private I2 and owner CLI replies, projected result states and command prompt arguments. The separate native capture run supplies editor chrome evidence.

Compile the extension and matching debug service, CLI and `i4_console` example. Use a checked private temporary directory as required by the combined-reads fixture. Set `AIRK_TEST_I4_AIRKCTL` to the absolute path of the private `i4_console.exe`, `AIRK_TEST_UI_NODE` to the pinned Node executable and `AIRK_UI_REVIEW_HOST_CONTROLS=1`. Set `AIRK_HOST_CONTROL_RECEIPT` to a fresh absolute file path under `temp/host-console` in the worktree. Set `AIRK_HOST_CONTROL_GIT` to the absolute Git executable. The fixture uses it only to prepare a fictional project that satisfies the existing recovery-copy checks for agent configuration edits. Run the ignored `combined_reads::ui_review::capture_ui_review` test. The launcher shuts down its own service after the assertions. This selection opens no editor and runs no agent. The Local records handoff opens a private headless browser to check the existing authenticated `airk open --path` destination. The driver retains the final path only. Set `AIRK_HOST_TERMINAL_CONTROLS=1` and `AIRK_TEST_UI_PYTHON` to the absolute Python runtime with pywin32 to exercise the real Win32 terminal controls on the same service. The terminal driver runs in a hidden console, prepares a preview without sending and records its observations in `terminal-controls.json` beside the host receipt.

For the compiled result panel, run `node --test packages/vscode/src/test/resultPanel.dom.test.mjs` with `AIRK_HOST_RESULT_CAPTURES` set to a checked directory under worktree temp. Optionally set `AIRK_HOST_RESULT_CAPTURE_SCENE` to one test scene, such as `editor-agents-result`. The headless run still checks every panel state and writes only the selected images.

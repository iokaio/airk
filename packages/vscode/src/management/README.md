# Management

AIRK Management uses the same Preact pages in Browser Admin and VS Code. The editor builds these pages from source and calls the verified private Admin session. The browser uses authenticated HTTP for the same service operations. Workspace selection, folder opening, agent setup and owner-only settings use the host that can perform them.

Choose a named folder, index, job or agent. Reviews describe the selected target and the change before applying it. For an unconfirmed change, check the original request where the service provides a receipt. Open **Technical details** to inspect, copy or save the complete public observations. **Help** opens the standalone guide.

## Source and checks

The shared page components are under [Browser Admin source](../../../admin/src). The editor entry and channel are under [editor webview source](../editorWebview). This directory owns editor navigation, the native session and action custody, and export delivery. The extension compile includes the Management browser bundle in the webview HTML and checks its input allowlist.

From a checkout with locked npm dependencies, type check Browser Admin, compile the extension and run its Management checks. Use the repository's checked Windows execution procedure and a private temporary directory. The Management DOM test launches the existing headless browser harness on a disposable loopback fixture.

```text
npm run typecheck --prefix packages/admin
npm run compile --prefix packages/vscode
node --test packages/vscode/out/test/management.test.js packages/vscode/out/test/managementScopedLogs.test.js packages/vscode/out/test/managementReceiptHistory.test.js
node --test packages/vscode/scripts/management-dom.test.mjs
```

For visual review, set `AIRK_MANAGEMENT_CAPTURE_DIR` to an empty, checked directory before the DOM test. The capture helper takes Dark and Light images at panel and browser sizes from the compiled editor renderer. The fixture supplies deterministic native replies and leaves the installed service and user profiles untouched. The same test checks each editor scene at a 600 px viewport in both palettes and reports navigation, actions, tabs, placeholders and selected values. Set `AIRK_MANAGEMENT_NARROW_CAPTURE_DIR` to an empty, checked directory to save the full narrow scenes.

During the scheduled native capture slot, run `node packages/vscode/scripts/management-native-capture.cjs <Code.exe> <directory>` with `AIRK_MANAGEMENT_VISIBLE_CAPTURE=1`. Use an empty, checked destination under `temp/management-review` and a fresh extension compile. The fixture opens a private VS Code development profile for each palette and exercises the repair confirmation, the Save picker and the clipboard limit notification. It cancels the confirmation and picker, retains the full-window PNGs and closes both editor profiles.

## Private service checks

The [Management service journey](../../../../scripts/ui-review/management-service-journey.mjs) runs through the shared native fixture launcher. It uses a hash-checked debug `airk` and `airksvc` pair, a private loopback service, and a fictional indexed folder. The editor journey uses the compiled Management HTML, the extension message handler and the real framed CLI session. The browser journey uses the private service's normal sign-in, HTTP requests and replies. The shared static overlay serves a fresh branch renderer at the same origin while the sealed bundle remains on the integration revision.

Set `AIRK_UI_REVIEW_DRIVER` to the absolute journey path for the native fixture hook. Set `AIRK_MANAGEMENT_LIVE_HOST` to `editor`, `browser` or `both`, and `AIRK_MANAGEMENT_LIVE_RECEIPT` to a fresh JSON file under the checked Management review directory. Supply the matching image hashes as `AIRK_MANAGEMENT_LIVE_CLI_SHA256` and `AIRK_MANAGEMENT_LIVE_SERVICE_SHA256` and record the native commit in `AIRK_MANAGEMENT_LIVE_NATIVE_REVISION`. For the browser, also supply the checked `branch-admin-assets.mjs` path as `AIRK_MANAGEMENT_STATIC_OVERLAY` and the source revision as `AIRK_MANAGEMENT_RENDERER_REVISION`.

For the visible Back to Workbench verification, use the scheduled editor slot and choose `returns` as the host. Set `AIRK_MANAGEMENT_RETURN_EDITOR` to Code.exe, `AIRK_MANAGEMENT_RETURN_DIRECTORY` to a fresh, checked directory and `AIRK_MANAGEMENT_VISIBLE_CAPTURE=1`. The private extension calls the registered Workbench and Management commands. The driver clicks both production Back to Workbench buttons and compares the active editor and exact native selection before and after each click.

The receipt names each exercised control and its native operation. The fixture launcher owns service shutdown and data removal. Keep the checked run log with the receipt so it establishes the private root, source revision, elapsed time and cleanup.

[Headless capture usage](../../../../scripts/ui-review/README.md) · [Verified Windows execution](../../../../CONTRIBUTING.md#checked-windows-execution)

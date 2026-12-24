# Workbench v2 webview delivery

Packet `WB-P0-WEBVIEW` · `feat/workbench2` base `20b558490889dd34b9359aa2889cf8567e4d971e` · 1 December 2026 (Denver)

## Decision

**Use the bundled-UI fallback with strict harness/service compatibility checks and an explicit browser route.** Do not make the VS Code panel depend on service-supplied executable UI assets in the current release.

The host-side mechanics work: an isolated VS Code webview fetched and verified a small manifest-described bundle, cached both files under their SHA-256 digests, loaded them as local webview resources under a nonce-bound CSP, made one real framed I2 health call, and received one `session_lost` event through the production `AirkctlSession` helper. The service-supplied half does **not** yet work as a release contract. The current debug foreground service exposed the I2 control/session plane but no Admin HTTP endpoint because it had no Genesis catalog, and the inspected Admin asset plane embeds a build-time file manifest but does not serve that manifest to an extension client. The positive bundle therefore used a deliberately synthetic loopback server; it proves the loader and renderer, not service-supplied delivery. The `@vscode/test-electron` package was unavailable, so the probe used the repository's maintained private-editor pattern: a real VS Code process with fresh `--user-data-dir` and `--extensions-dir` plus `--extensionTestsPath`. No dependency or `package.json` contribution changed.

This is the requested fallback condition in [decision 13](../decisions.md) and the [Phase 0 plan](../implementation-plan.md#phase-0--establish-the-baseline-and-resolve-design-dependencies): shared UI source is acceptable, but a service-only executable bundle is not an evidence-complete delivery path yet.

## Probe implementation and custody

- `packages/vscode/src/workbenchSpike/bundleLoader.ts` parses `airk.workbench-ui-manifest/1`, bounds the manifest/files, verifies bytes and optional byte counts, removes stale cache entries, stages each write privately, fsyncs it, verifies again and renames it to `<cache>/<sha256>/<name>`.
- `packages/vscode/src/workbenchSpike/view.ts` creates a real `WebviewPanel`, limits `localResourceRoots` to its cache, gives the external script a per-panel nonce, sets `connect-src 'none'`, uses the real `AirkctlSession`, and forwards helper events back through `acquireVsCodeApi().postMessage`.
- `scripts/dev/workbench-probes/webview/test-loader.cjs` covers the cache refusal and recovery cases.
- `scripts/dev/workbench-probes/webview/run.cjs` starts one no-feature debug `airk` and matched `airkctl` from this worktree's `target`, one loopback bundle fixture, and one fresh private VS Code process. It stops the native pair and waits for the owned editor to close.
- Both directories have READMEs. The spike is not imported by `serviceExtension.ts`, does not add a command/view/activation event, and is excluded from the existing VSIX `files` allowlist. [Spike README](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/workbenchSpike/README.md) · [Probe README](https://github.com/iokaio/airk/blob/v1.9.0/scripts/dev/workbench-probes/webview/README.md)

The shell process, its token default owner, the interactive Explorer owner and the created identity probe all matched `TYAI\tdotn` / `S-1-5-21-3678370870-3858642417-826968105-1002`. The probe was `temp\wb-p0-webview-identity-probe.txt`; its owner was the same SID. Every maintained source file was created under the approved repository root and audited after creation. The isolated editor profile and service control directory were below `temp\webview-probe\integrated-final2` in this worktree. [Windows execution guard](../../../../scripts/dev/assert-human-execution.ps1)

## Integrated result

The final receipt is `temp\webview-probe\integrated-final2\result.json` (ignored evidence, retained in this worktree). It records:

| Observation | Result | Classification |
| --- | --- | --- |
| Fresh VS Code UI process | exit code 0; fresh user-data and extension directories under this worktree | Integrated |
| Verified local bundle | 2 files; 2 refreshed; 0 cache hits; JavaScript 532 bytes and CSS 88 bytes | Integrated |
| CSP | `default-src 'none'`, `script-src` with VS Code's local webview source plus a random nonce, `connect-src 'none'`, no command URLs | Integrated |
| One ApiPort/I2 call | rendered webview requested one `health` control call; the reply named the exact isolated service instance and `airkctl` executable digest | Integrated |
| One helper event | rendered webview received `session_lost` / `session_image_changed` after deliberate production-helper unbind | Integrated |
| Owned service close | shutdown returned `stopping`; the child exited and the service process closed | Integrated |
| Real Admin endpoint/assets | unavailable: `native HTTP endpoint is not available` in the catalog-less debug foreground fixture | Unavailable |
| Service-supplied Workbench manifest | no production route exists in the inspected Admin plane; not exercised from a real service | Unavailable |

The integrated command completed in **5,980 ms** with **1 test passed, 0 failed**:

```powershell
node .\scripts\dev\workbench-probes\webview\run.cjs `
  --repo $PWD --run-root .\temp\webview-probe\integrated-final2 `
  --editor C:\Users\tdotn\AppData\Local\Programs\Microsoft VS Code\Code.exe `
  --airk .\target\debug\airk.exe --airkctl .\target\debug\airkctl.exe `
  --report .\temp\webview-probe\integrated-final2\result.json
```

The actual health result carried the isolated process ID, service instance, version `1.8.213`, the expected executable SHA-256 and the human SID. The synthetic manifest bound these two file hashes:

- `app.js`: `4b31d23b06f24249fdc21e72c52a4b581883a9b57cd4a217bba7add26774e454`
- `app.css`: `5e9c3a06020ef8915b392eb41a0be316ce64adfba47b7d1e8a16bf08f76df721`

This integration **does not** claim that the bundle came from AIRK. The positive loader route came from `http://127.0.0.1:<fixture-port>` while the independent, real I2 pair supplied the API and helper event. Conflating them would fabricate the missing Phase 0 result.

## Negative cases

Focused loader cases ran in **108 ms** with **5 passed, 0 failed**:

```powershell
node .\scripts\dev\workbench-probes\webview\test-loader.cjs $PWD .\temp\webview-probe\unit-final
```

| Case | Required behavior | Observed classification |
| --- | --- | --- |
| Corrupted download | Reject `bundle_digest_mismatch`; never publish a final cache file | Unit-tested |
| Partial write/interrupted rename | Remove staging file; never expose a final digest entry | Unit-tested |
| Stale cache | Re-hash, remove and refetch changed bytes; accept only expected digest | Unit-tested |
| Service absent | Reject `bundle_service_unavailable`; do not create a cache record or panel | Unit-tested |
| Valid warm cache | Reuse only exact digest/size matches and avoid file fetches | Unit-tested |

The same loader refuses paths outside the flat reviewed file grammar, unknown manifest schema, oversized manifests/files, invalid digests and missing `app.js` or `app.css`. Atomic staging failures remain explicit rather than becoming a success-shaped empty UI.

## Why the service-supplied contract did not pass

**Inspected.** The Admin build owner treats `crates/airk-cli/admin-assets/manifest.json` as a build-time seal and embeds the named assets. Runtime lookup is exact-name lookup over generated `ADMIN_ASSETS`; the manifest itself is not a UI endpoint. The service's HTTP owner starts only when the resident catalog gate exists. A foreground development root without Genesis deliberately runs without that gate and therefore did not publish `http-1/endpoint.json` or a listener. [Admin asset owner](../../../../crates/airk-https/src/admin_plane/assets.rs) · [Admin route owner](../../../../crates/airk-https/src/admin_plane/mod.rs) · [HTTP owner](../../../../crates/airk-service/src/service_runtime/http.rs) · [I3 contract](../../../../crates/airk-https/src/admin_plane/CONTRACT.md)

The existing `airk-admin-assets/1` manifest can seal build output, but it has no service discovery URL, Workbench UI contract version, extension/harness compatibility range, file content headers at a served manifest, recovery state or reconnect behavior. The extension also has no agreed I2 capability to discover it. Adding only `/admin/assets/manifest.json` would not close the missing contract: the host still needs exact service-instance/manifest custody, compatibility semantics, bounded download identity, and fallback behavior when the service is old, absent or draining. These are 1E contract decisions, not inferred hashes from `index.html` SRI.

The pair build used:

```powershell
$env:CARGO_INCREMENTAL='1'
cargo build --locked -p airk-cli --bin airk -p airkctl --bin airkctl `
  --no-default-features --timings
```

It finished in **180 s**, produced the matched `target\debug\airk.exe` / `airkctl.exe`, and retained 7,315,155,423 bytes in this worktree's `target`. The Cargo timing receipt is `target\cargo-timings\cargo-timing-20261202T064016698Z-f70e87025bc90e89.html`. This was a prerequisite build, not a shipping native qualification. The no-feature development role intentionally did not create the admitted installed catalog that would otherwise start the HTTP owner.

## Browser sign-in and peer admission

**Inspected.** Browser Admin and editor Workbench are distinct trust planes. `airkctl admin open` obtains a single-use launch code through the owner pipe, `A1` exchanges it for independent cookie and anti-forgery custody, and I3 admits same-user peers. The Admin contract stores only SHA-256 digests of the three secrets, bounds outstanding launch codes/sessions, and binds a session to the service incarnation. The native observer checks the TCP owner on Windows, `/proc` UID on Linux and the client socket/effective UID on macOS; failure refuses rather than guessing. [Admin contract](../../../../crates/airk-https/src/admin_plane/CONTRACT.md) · [Admin endpoint contract](../../../../crates/airk-endpoint/src/admin_contract/CONTRACT.md)

The VS Code spike does not use or leak browser credentials. Its extension host runs an `airkctl session --owner-watch` helper, and the webview only sends opaque requests through `postMessage`. That is the correct local editor topology. Browser sign-in remains a separate explicit route: create/open a launch URL on the host where AIRK actually runs and show that route in a real browser. Do not copy cookies, launch codes or service URLs into the webview document.

In Remote SSH, WSL or a container, a browser on the UI machine does not become a same-user peer of a loopback service on the remote machine. Port forwarding can make a network path available, but AIRK's launch code, service instance, origin/host, cookie and peer proof still have to be tested and admitted on that topology. VS Code forwarding alone is not an authorization contract.

## Topology consequences

The AIRK extension declares `extensionKind: ["workspace"]`; VS Code therefore runs it where the workspace lives. [AIRK manifest](../../../../packages/vscode/package.json) · [VS Code extension host](https://code.visualstudio.com/api/advanced-topics/extension-host#preferred-extension-location)

| Topology | VS Code extension host | AIRK service/helper/cache | Workspace | Browser / UI consequence |
| --- | --- | --- | --- | --- |
| Local desktop | Local Node extension host | Same Windows/macOS/Linux user; one helper per editor window; local cache | Local | Preferred native editor route; helper talks by I1/I2. A browser route launches against this same service/host. |
| Remote SSH | Remote Node extension host on SSH server | Must be installed and matched on the SSH server; helper/cache live there | SSH server | VS Code's renderer is local, but its webview resources and host actions cross VS Code's remote channel. A local Windows/macOS AIRK service is the wrong service. Forwarding a browser port does not change the workspace/service owner. [Remote SSH](https://code.visualstudio.com/docs/remote/ssh) |
| WSL | WSL remote Node extension host | Linux service/helper/cache must run inside that distribution | WSL | The Windows AIRK installation is not automatically the WSL service. A Windows browser route needs an explicit tested WSL reachability/admission decision. [WSL](https://code.visualstudio.com/docs/remote/wsl) |
| Dev container | Container Node extension host | Service/helper/cache must run in that container, unless a separately reviewed boundary supplies them | Container/mounted workspace | UI is rendered locally; native actions and loopback addresses resolve in the container extension host. AIRK must not silently bind to a different host/container. [Dev Containers](https://code.visualstudio.com/docs/devcontainers/containers) |

The bundled-UI fallback avoids making extension rendering depend on a remote service downloading executable bytes into the remote extension host. The extension, helper and service still must be version-compatible in the topology above. A remote window with the extension installed only locally is not a supported AIRK window because `extensionKind: workspace` puts native execution on the remote side.

## Marketplace and runtime executable assets

**Inspected, no explicit permission found.** Microsoft's public VS Code publishing guide describes distribution as a packaged VSIX and publishing that package with `vsce`; the package is what VS Code/Marketplace installs and can inspect. The public page lists SVG and image publication restrictions but does not contain an express rule authorizing an extension to fetch a separately installed service's executable webview JavaScript at runtime. [Publishing extensions](https://code.visualstudio.com/api/working-with-extensions/publishing-extension)

VS Code's webview guidance does give the applicable security baseline: webviews are separate iframe-like contexts; use `asWebviewUri` and `localResourceRoots`, restrict scripts with a CSP, and use a nonce for script execution. The integrated probe followed that model and disabled `connect-src` from the webview itself. [Webview security](https://code.visualstudio.com/api/extension-guides/webview#security)

The general Microsoft Marketplace policy requires accurate functionality, limitations and prerequisites, and applies security/functionality expectations, but it is not an explicit VS Code-extension rule for runtime UI downloads. [Marketplace general listing policies](https://learn.microsoft.com/en-us/legal/marketplace/certification-policies). Therefore the evidence does **not** justify calling runtime service-supplied JavaScript prohibited. It also does not justify calling it pre-approved: absent published authorization, code hidden from the VSIX at review time is a distribution/review risk. The bundled UI fallback is the lower-risk choice and keeps executable UI bytes inside the published VSIX.

If a future service-supplied lane is desired, obtain explicit Marketplace review or documented publisher confirmation before release. The technical implementation still needs a versioned served manifest, signed/identity-bound service discovery, content digests, strict CSP, an atomic digest cache, offline fallback, and a browser route. A local SHA-256 alone authenticates consistency with the manifest, not the publisher or service binary.

## Recommended compatibility contract

Use one shared UI source and produce two reviewed artifacts:

1. **VS Code fallback.** Bundle the UI into the VSIX. Advertise only operations supported by the connected service's contract range; never require an exact extension/service version. On an incompatible operation, render its explicit unavailable/refused state rather than emulating it in TypeScript. Keep native results, readiness, coverage, retry and error fields complete.
2. **Browser route.** Serve the same shared UI as part of the installed service/browser package. `airkctl admin open` or its Workbench successor owns the owner-only launch and the explicit browser navigation. This is a separate package and trust plane, not a justification for remote executable bytes in the VSIX.
3. **Future service-supplied option.** Gate it behind a reviewed capability such as a versioned I2 `workbench-ui/1` operation. Require service-instance identity, schema, UI build identity, supported harness range, per-file SHA-256/size/content type and bounded reconnect/fallback. Prove the route against an admitted installed service, not only a foreground development listener. Keep the bundled fallback if absent, incompatible or corrupt.

The compatibility check is between the harness and the service's advertised operation contract, not `extension.version === service.version`. The loader may use a compatible service manifest later, but it must still revalidate every file and keep the last verified fallback available.

## Validation receipts

| Command | Result |
| --- | --- |
| `npx --prefix packages/vscode tsc -p packages/vscode/tsconfig.json --pretty false` | Pass in **7,554 ms**; no TypeScript diagnostics |
| `npm run compile --prefix packages/vscode` | Pass in **14,709 ms**; full host/webview/assistance compile and generated-asset checks completed |
| `node .\scripts\dev\workbench-probes\webview\test-loader.cjs $PWD .\temp\webview-probe\unit-final` | **5 passed, 0 failed** in **108 ms** |
| `node --check .\scripts\dev\workbench-probes\webview\run.cjs` | Pass in **63 ms** |
| Integrated command above | **1 passed, 0 failed** in **5,980 ms**; editor and service exited 0/closed |
| `npm ci --ignore-scripts --no-audit --no-fund --prefix packages/vscode` | Pass; 173 packages; no lockfile diff; node_modules 94,540,675 bytes |
| `npm ci --ignore-scripts --no-audit --no-fund --prefix packages/admin` | Pass; 29 packages; no lockfile diff; node_modules 37,049,422 bytes |
| `git diff --check` | Pass |

Retained ignored outputs are 7,315,155,423 bytes in `target`, 27,142,112 bytes in the retained `temp\webview-probe` evidence, 94,540,675 bytes in the VS Code `node_modules`, and 37,049,422 bytes in the Admin `node_modules`. The recursive audit found **0 foreign owners and 0 reparse points** across those roots and `out/workbenchSpike`.

`pwsh -NoProfile -File scripts/check-repo.ps1` did not complete: it stopped at the pre-existing stale `docs/history/campaigns/bearing/FAILURE.md` link `../codex-analysis/`. That path is outside this packet's owned files. No Rust tests or full extension suite were selected because no Rust/product-shipping behavior changed. The integrated probe is a real editor/process journey, but it is Windows-only local qualification: Remote SSH, WSL, dev containers, macOS peer observation and Marketplace review were inspected, not executed. There were no paid model calls and no repository indexing.
## Follow-up

**Blockers and owners.** The transport/host owner cannot claim service-supplied UI until it adds and reviews the served manifest/capability and proves it through an admitted installed service. The cross-host owner must qualify the remote helper/service placement and browser route on SSH, WSL and a dev container. The release owner must obtain an explicit Marketplace position before shipping runtime executable UI bytes outside the VSIX. None blocks the bundled fallback.

**Next executable action.** In 1E, freeze the versioned I2/I3 UI-harness capability and compatibility matrix, retain the spike's cache/security behavior, and wire the shared bundled UI to the existing Workbench view without changing the `ApiPort` or event ownership demonstrated here.
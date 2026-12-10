<!-- SPDX-License-Identifier: Apache-2.0 -->
# VS Code extension on the installed service

Use the separately authenticated native service installer and the reviewed universal VSIX from the same release. Run the [isolated extension suite](Invoke-ExtensionSuite.ps1) from the checkout. The launcher checks the VSIX digest and creates private, human-owned editor profiles and extension directories under the checkout’s receipt root.

```powershell
.\scripts\integrated-suite\Invoke-ExtensionSuite.ps1 -Vsix $candidateVsix -VsixSha256 $reviewedSha256 -Case '13.1','13.2','13.3','13.6'
```

Case 13.1 opens the Activity Bar entry and checks the singleton Workbench editor. The search and citation cases compare native results and open the selected source path and line. Case 13.6 opens Workbench Help without a folder and looks up a native tool definition. The other cases in [the driver](extension-cases.cjs) cover multi-root scope, selection search, saved records, restart and isolated uninstall. Select the service-removal case separately on its designated disposable installation.

Record the service install identity and native version, the VSIX SHA-256, the selected case IDs, and their receipts. The release’s installed gate authenticates the native program separately from the universal VSIX.

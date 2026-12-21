<!-- SPDX-License-Identifier: Apache-2.0 -->
# VS Code extension on the installed service

Use the separately authenticated native service installer and the reviewed VSIX for this platform from the same release. Run the [isolated extension suite](Invoke-ExtensionSuite.ps1) from the checkout. The launcher checks the VSIX digest and creates private, human-owned editor profiles and extension directories under the checkout’s receipt root.

```powershell
.\scripts\integrated-suite\Invoke-ExtensionSuite.ps1 -Vsix $candidateVsix -VsixSha256 $reviewedSha256 -Case '13.1','13.2','13.3','13.6'
```

Case 13.1 opens the AIRK setup side bar, then uses **Open Workbench** and checks that opening it again focuses the same editor. The search and citation cases compare native results and open the selected source path and line. Case 13.6 opens Help without a folder and looks up a native tool definition. The other cases in [the driver](extension-cases.cjs) cover multi-root scope, selection search, saved records, restart and isolated uninstall. Select the service-removal case separately on its designated disposable installation.

## 13.12 browser import handoff

Case 13.12 is an operator check in the coordinator's private desktop lane. The 10 December owner decision retired editable native requests from the editor and kept exact operations in the `airk` CLI. Browser Workbench owns the portable transfer in **Local records**. [Owner decision](../../docs/campaigns/workbench-v2/ui-fix-inventory.md#owner-decisions-on-the-interface) · [N15 operator check](../../docs/campaigns/workbench-v2/ui-manual-verification-1.9.md#run-activity-and-records)

1. Confirm the coordinator's desktop lane routes browser handoffs to its private browser profile. Open the private VS Code profile against the disposable installation. In Management, apply one fixture project and one of its indexes in **Projects**.
2. Open **Record settings**, choose **Saved searches and workflow guides**, then choose **Import saved searches and guides** and **Open browser Workbench**.
3. Verify the new browser page is already signed in and shows **Saved records** for the exact fixture project at `/admin/spaces/<project-id>/workbench/records`. Keep the final route and a private capture as the 13.12 receipt. The 6.11 browser download and native v3 round trip cover the transfer itself.

Record the service install identity and native version, the VSIX SHA-256, the selected case IDs, and their receipts. The release’s installed gate authenticates the native program separately from the universal VSIX.
